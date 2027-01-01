// Reads and decodes one video for the app, in a process of its own.
//
// A video may come from anyone, so nothing here is trusted with more than the
// work: it opens no file and no connection, asks the app for each piece of the
// video, and on a Mac shuts itself in a sandbox before the first byte is read. A
// file that breaks it ends this process and no other.
//
// It speaks on stdin and stdout, in messages of a fixed head and what follows
// it. `src/wire.rs` is the other end and lists them.

#include <errno.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/display.h>
#include <libavutil/hwcontext.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>

#ifdef __APPLE__
#include <VideoToolbox/VideoToolbox.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <sys/sysctl.h>
int sandbox_init(const char *profile, uint64_t flags, char **error);
#endif

enum { DATA = 1, SEEK = 2, WANT = 3 };
enum { READ = 1, OPEN = 2, START = 3, FRAME = 4, SOUND = 5, END = 6, FAIL = 7, SAYS = 8, BEAT = 9 };
enum { HAS_PICTURE = 1, HAS_SOUND = 2 };

typedef struct {
    uint32_t kind, serial;
    int64_t a, b;
    uint64_t len;
} Head;

typedef struct {
    uint32_t width, height;
    uint32_t format, matrix, transfer, gamut, turn, spare;
} Shape;

#define RATE 48000
#define FRAME_BYTES (2 * sizeof(float))
#define PIECE (256 * 1024)
/// What the app gives or takes at most: of the file at once, and of a picture's side.
#define MOST_READ (1 << 20)
#define MOST_SIDE 8192
#define MAX_PIXELS (8192 * 4352)
/// What is read ahead of need, so a slow machine's next piece is here in time.
#define AHEAD_BYTES (16 << 20)
#define AHEAD_PACKETS 256
/// Packets held while the other kind is looked for, in a file that keeps them far apart.
#define MOST_BYTES (192 << 20)
#define BROKEN_AFTER 300
#define MOST_GAP (600LL * RATE)
#define MOST_TIME (366LL * 24 * 3600 * AV_TIME_BASE)

typedef struct Held {
    AVPacket *packet;
    struct Held *next;
} Held;

typedef struct {
    Held *first, **last;
    int64_t bytes;
    int count;
} Queue;

typedef struct {
    AVStream *stream;
    AVCodecContext *codec;
    Queue queue;
    /// How much may be sent since the last seek, and how much was: frames, or samples.
    int64_t allowed, sent;
    int done, errors;
} Track;

static struct {
    int64_t len, at;
    AVFormatContext *format;
    Track picture, sound;
    AVBufferRef *hardware;
    /// Whether the chip has the picture, and whether it is never to have it again.
    int chip, no_hardware;
    int plain;
    int64_t scan;

    uint32_t serial, next_serial;
    int seek_asked, seek_exact;
    int64_t seek_to;

    int64_t base, duration;
    /// Where playing starts after a seek, or -1 before that is known.
    int64_t start, target;
    /// When the last picture decoded was due, or INT64_MIN before the first.
    int64_t last_at;
    /// Whether the file says in what order pictures are decoded, and not when each is due.
    int untimed;
    int exact, ended, moved;
    int64_t shown;
    AVFrame *frame, *plain_frame, *kept;
    struct SwsContext *scale;
    struct SwrContext *resample;
    AVChannelLayout layout;
    int sample_format, sample_rate;
    /// Silence owed, and the samples that come after it.
    int64_t silence, late_count;
    float *late, *late_from;
    uint8_t *pixels;
    size_t pixels_len;
    int64_t last_word;
} it;

static int64_t now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void write_all(const void *from, size_t len) {
    const uint8_t *at = from;
    while (len) {
        ssize_t n = write(1, at, len);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) _exit(0);
        at += n;
        len -= n;
    }
}

static void read_all(void *into, size_t len) {
    uint8_t *at = into;
    while (len) {
        ssize_t n = read(0, at, len);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) _exit(0);
        at += n;
        len -= n;
    }
}

static void say(uint32_t kind, int64_t a, int64_t b, const void *more, size_t len) {
    Head head = {kind, it.serial, a, b, len};
    write_all(&head, sizeof head);
    if (len) write_all(more, len);
    it.last_word = now_ms();
}

static void tell(uint32_t kind, const char *what) {
    say(kind, 0, 0, what, strlen(what));
}

static _Noreturn void fail(const char *why) {
    tell(FAIL, why);
    _exit(0);
}

/// Long work is no hang while this is heard.
static void beat(void) {
    if (now_ms() - it.last_word > 1000) say(BEAT, 0, 0, NULL, 0);
}

/// Takes one message, and returns what it was.
static uint32_t take(Head *head) {
    read_all(head, sizeof *head);
    if (head->kind == SEEK) {
        it.seek_asked = 1;
        it.seek_to = head->a;
        it.seek_exact = head->b != 0;
        it.next_serial = head->serial;
        it.picture.allowed = it.sound.allowed = 0;
    } else if (head->kind == WANT && head->serial == it.next_serial) {
        it.picture.allowed = head->a;
        it.sound.allowed = head->b;
    }
    return head->kind;
}

/// Takes what the app has said, and with `wait` the next thing it says.
static void listen_to_app(int wait) {
    struct pollfd in = {0, POLLIN, 0};
    Head head;
    while (poll(&in, 1, wait ? -1 : 0) > 0) {
        take(&head);
        wait = 0;
    }
}

static int read_piece(void *_, uint8_t *into, int size) {
    if (it.at >= it.len) return AVERROR_EOF;
    // FFmpeg asks for a frame larger than its own buffer whole.
    int64_t want = FFMIN3(size, MOST_READ, it.len - it.at);
    say(READ, it.at, want, NULL, 0);
    Head head;
    while (take(&head) != DATA) {}
    if (head.len > (uint64_t)want) _exit(1);
    read_all(into, head.len);
    it.at += head.len;
    if (head.b) return AVERROR(EIO);
    return head.len ? (int)head.len : AVERROR_EOF;
}

static int64_t seek_piece(void *_, int64_t to, int whence) {
    if (whence & AVSEEK_SIZE) return it.len;
    whence &= ~AVSEEK_FORCE;
    if (whence == SEEK_CUR) to += it.at;
    if (whence == SEEK_END) to += it.len;
    if (to < 0) return AVERROR(EINVAL);
    return it.at = to;
}

static void push(Queue *queue, AVPacket *packet) {
    Held *held = av_malloc(sizeof *held);
    if (!held) fail("out of memory");
    *held = (Held){packet, NULL};
    *queue->last = held;
    queue->last = &held->next;
    queue->bytes += packet->size;
    queue->count++;
}

static AVPacket *pop(Queue *queue) {
    Held *held = queue->first;
    if (!held) return NULL;
    AVPacket *packet = held->packet;
    queue->first = held->next;
    if (!queue->first) queue->last = &queue->first;
    queue->bytes -= packet->size;
    queue->count--;
    av_free(held);
    return packet;
}

static void drop_all(Queue *queue) {
    for (AVPacket *packet; (packet = pop(queue));) av_packet_free(&packet);
}

/// Reads one packet into the queue it is for.
static void read_packet(void) {
    AVPacket *packet = av_packet_alloc();
    if (!packet) fail("out of memory");
    int got = av_read_frame(it.format, packet);
    if (got < 0) {
        av_packet_free(&packet);
        if (got != AVERROR(EAGAIN)) it.ended = 1;
        return;
    }
    Track *track = it.picture.stream && packet->stream_index == it.picture.stream->index ? &it.picture
                 : it.sound.stream && packet->stream_index == it.sound.stream->index     ? &it.sound
                                                                                         : NULL;
    if (track && !track->done) push(&track->queue, packet);
    else av_packet_free(&packet);
}

static enum AVPixelFormat pick_format(AVCodecContext *codec, const enum AVPixelFormat *offered) {
    for (const enum AVPixelFormat *f = offered; *f != AV_PIX_FMT_NONE; f++) {
        const AVPixFmtDescriptor *about = av_pix_fmt_desc_get(*f);
        int hardware = about && about->flags & AV_PIX_FMT_FLAG_HWACCEL;
        if (!hardware) return *f;
        if (*f == AV_PIX_FMT_VIDEOTOOLBOX && it.chip) return *f;
    }
    return AV_PIX_FMT_NONE;
}

#ifdef __APPLE__
static struct {
    enum AVCodecID id;
    CMVideoCodecType type;
    int decodes;
} chips[] = {
    {AV_CODEC_ID_H264, kCMVideoCodecType_H264},
    {AV_CODEC_ID_HEVC, kCMVideoCodecType_HEVC},
    {AV_CODEC_ID_VP9, 'vp09'},
    {AV_CODEC_ID_AV1, 'av01'},
};

static void ask_chip(void) {
    for (size_t i = 0; i < sizeof chips / sizeof *chips; i++) {
        // Without it the system never says it decodes VP9 or AV1.
        if (chips[i].type == 'vp09' || chips[i].type == 'av01')
            VTRegisterSupplementalVideoDecoderIfAvailable(chips[i].type);
        chips[i].decodes = VTIsHardwareDecodeSupported(chips[i].type);
    }
}
#endif

static int on_chip(enum AVCodecID id) {
#ifdef __APPLE__
    for (size_t i = 0; i < sizeof chips / sizeof *chips; i++)
        if (chips[i].id == id) return chips[i].decodes && it.hardware && !it.no_hardware;
#endif
    return 0;
}

static const AVCodec *decoder_for(enum AVCodecID id) {
    // FFmpeg's own AV1 decoder only hands the work to the chip.
    if (id == AV_CODEC_ID_AV1) return avcodec_find_decoder_by_name(on_chip(id) ? "av1" : "libdav1d");
    return avcodec_find_decoder(id);
}

/// Opens the decoder of `track`, or says why it can't.
static const char *open_track(Track *track) {
    const AVCodec *decoder = decoder_for(track->stream->codecpar->codec_id);
    if (!decoder) return "no decoder";
    avcodec_free_context(&track->codec);
    AVCodecContext *codec = track->codec = avcodec_alloc_context3(decoder);
    if (!codec || avcodec_parameters_to_context(codec, track->stream->codecpar) < 0) return "a broken header";
    codec->pkt_timebase = track->stream->time_base;
    codec->max_pixels = MAX_PIXELS;
    if (track == &it.picture) {
        it.chip = on_chip(track->stream->codecpar->codec_id);
        long cores = sysconf(_SC_NPROCESSORS_ONLN);
        // FFmpeg has each thread open the chip anew, over and over.
        codec->thread_count = it.chip ? 1 : (int)av_clip64(cores, 1, 8);
        codec->get_format = pick_format;
        if (it.chip) codec->hw_device_ctx = av_buffer_ref(it.hardware);
    }
    return avcodec_open2(codec, decoder, NULL) < 0 ? "a decoder that would not open" : NULL;
}

/// How far the picture is turned, in quarters clockwise.
static uint32_t turned(const AVStream *stream) {
    const AVCodecParameters *par = stream->codecpar;
    const AVPacketSideData *side =
        av_packet_side_data_get(par->coded_side_data, par->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    if (!side || side->size < 9 * sizeof(int32_t)) return 0;
    double turn = -av_display_rotation_get((const int32_t *)side->data);
    if (!(turn > -720 && turn < 720)) return 0;
    return (uint32_t)((int)(turn / 90 + (turn < 0 ? -0.5 : 0.5)) + 8) % 4;
}

/// Width and height to draw at: even, with pixels that are square, and no side too long to send.
static void drawn_size(int w, int h, AVRational pixel, uint32_t *width, uint32_t *height) {
    if (pixel.num > 0 && pixel.den > 0 && pixel.num != pixel.den) {
        int64_t wide = av_rescale(w, pixel.num, pixel.den);
        if (wide >= 2 && wide <= MOST_SIDE) w = (int)wide;
    }
    int side = FFMAX(w, h);
    if (side > MOST_SIDE) {
        w = (int)av_rescale(w, MOST_SIDE, side);
        h = (int)av_rescale(h, MOST_SIDE, side);
    }
    *width = FFMAX(w & ~1, 2);
    *height = FFMAX(h & ~1, 2);
}

/// The time of the last packet, for a file that says no length, as a browser's own recordings.
static int64_t find_length(void) {
    if (it.len > it.scan) return -1;
    it.moved = 1;
    int64_t last = -1;
    AVPacket *packet = av_packet_alloc();
    while (packet && av_read_frame(it.format, packet) >= 0) {
        AVStream *stream = it.format->streams[packet->stream_index];
        int64_t at = packet->pts != AV_NOPTS_VALUE ? packet->pts : packet->dts;
        if (at != AV_NOPTS_VALUE)
            last = FFMAX(last, av_rescale_q(at + packet->duration, stream->time_base, AV_TIME_BASE_Q));
        av_packet_unref(packet);
        beat();
    }
    av_packet_free(&packet);
    avformat_seek_file(it.format, -1, INT64_MIN, it.base, it.base, 0);
    return last > it.base ? last - it.base : -1;
}

static void open_file(void) {
    uint8_t *buffer = av_malloc(PIECE);
    AVFormatContext *format = it.format = avformat_alloc_context();
    if (!buffer || !format) fail("out of memory");
    format->pb = avio_alloc_context(buffer, PIECE, 0, NULL, read_piece, NULL, seek_piece);
    if (!format->pb) fail("out of memory");
    format->flags |= AVFMT_FLAG_CUSTOM_IO;
    format->probesize = 4 << 20;
    format->max_analyze_duration = 3 * AV_TIME_BASE;
    format->max_streams = 64;
    if (avformat_open_input(&it.format, "", NULL, NULL) < 0) fail("no video it can read");
    format = it.format;
    if (avformat_find_stream_info(format, NULL) < 0) fail("a broken file");

    int picture = av_find_best_stream(format, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
    if (picture >= 0 && format->streams[picture]->disposition & AV_DISPOSITION_ATTACHED_PIC) picture = -1;
    int sound = av_find_best_stream(format, AVMEDIA_TYPE_AUDIO, -1, picture, NULL, 0);
    for (unsigned i = 0; i < format->nb_streams; i++)
        if ((int)i != picture && (int)i != sound) format->streams[i]->discard = AVDISCARD_ALL;

    char word[200];
    if (picture >= 0) {
        it.picture.stream = format->streams[picture];
        const char *why = open_track(&it.picture);
        if (why) {
            snprintf(word, sizeof word, "%s for its picture (%s)", why,
                     avcodec_get_name(it.picture.stream->codecpar->codec_id));
            fail(word);
        }
    }
    if (sound >= 0) {
        it.sound.stream = format->streams[sound];
        const char *why = open_track(&it.sound);
        if (why) {
            snprintf(word, sizeof word, "%s for its sound (%s)", why,
                     avcodec_get_name(it.sound.stream->codecpar->codec_id));
            tell(SAYS, word);
            it.sound.stream->discard = AVDISCARD_ALL;
            it.sound.stream = NULL;
            avcodec_free_context(&it.sound.codec);
        }
    }
    if (!it.picture.stream && !it.sound.stream) fail("no picture and no sound");

    it.untimed = !strcmp(format->iformat->name, "avi");
    it.base = format->start_time == AV_NOPTS_VALUE ? 0 : format->start_time;
    it.duration = format->duration > 0 ? format->duration : find_length();

    Shape shape = {0};
    if (it.picture.stream) {
        const AVCodecParameters *par = it.picture.stream->codecpar;
        AVRational pixel = av_guess_sample_aspect_ratio(format, it.picture.stream, NULL);
        drawn_size(par->width, par->height, pixel, &shape.width, &shape.height);
        shape.turn = turned(it.picture.stream);
    }
    int64_t has = (it.picture.stream ? HAS_PICTURE : 0) | (it.sound.stream ? HAS_SOUND : 0);
    say(OPEN, it.duration, has, &shape, sizeof shape);
}

static int64_t time_of(int64_t stamp, const AVStream *stream) {
    return av_rescale_q(stamp, stream->time_base, AV_TIME_BASE_Q) - it.base;
}

/// When a decoded picture is due. An avi only numbers its frames as they are decoded, so
/// there it is the time of the packet that brought it out, less those the decoder holds back.
static int64_t due_at(AVFrame *frame) {
    AVStream *stream = it.picture.stream;
    AVRational rate = av_guess_frame_rate(it.format, stream, frame);
    int known = rate.num > 0 && rate.den > 0;
    int64_t stamp = it.untimed ? frame->pkt_dts : frame->best_effort_timestamp;
    int64_t at = it.target;
    if (stamp != AV_NOPTS_VALUE) {
        at = av_clip64(time_of(stamp, stream), -MOST_TIME, MOST_TIME);
        int held = av_clip(it.picture.codec->has_b_frames, 0, 16);
        if (it.untimed && known) at -= av_rescale(held * (int64_t)AV_TIME_BASE, rate.den, rate.num);
    }
    // The last few come out with no packet to bring them, or several with one.
    if (it.last_at != INT64_MIN && (stamp == AV_NOPTS_VALUE || (it.untimed && at <= it.last_at)))
        at = it.last_at + (known ? av_clip64(av_rescale(AV_TIME_BASE, rate.den, rate.num), 1, AV_TIME_BASE) : 1);
    return it.last_at = at;
}

static void starts_at(int64_t at) {
    it.start = FFMAX(at, 0);
    say(START, it.start, 0, NULL, 0);
}

static int is_hdr(const AVFrame *frame) {
    return frame->color_trc == AVCOL_TRC_SMPTE2084 || frame->color_trc == AVCOL_TRC_ARIB_STD_B67;
}

static void describe(const AVFrame *frame, Shape *shape) {
    int matrix = frame->colorspace;
    if (matrix == AVCOL_SPC_BT2020_NCL || matrix == AVCOL_SPC_BT2020_CL) shape->matrix = 2;
    else if (matrix == AVCOL_SPC_BT470BG || matrix == AVCOL_SPC_SMPTE170M || matrix == AVCOL_SPC_FCC) shape->matrix = 0;
    else if (matrix == AVCOL_SPC_UNSPECIFIED) shape->matrix = frame->height >= 720 ? 1 : 0;
    else shape->matrix = 1;
    switch (frame->color_trc) {
    case AVCOL_TRC_IEC61966_2_1: shape->transfer = 0; break;
    case AVCOL_TRC_LINEAR: shape->transfer = 2; break;
    case AVCOL_TRC_SMPTE2084: shape->transfer = 3; break;
    case AVCOL_TRC_ARIB_STD_B67: shape->transfer = 4; break;
    default: shape->transfer = 1;
    }
    if (frame->color_primaries == AVCOL_PRI_BT2020) shape->gamut = 2;
    else if (frame->color_primaries == AVCOL_PRI_SMPTE432) shape->gamut = 1;
}

static void copy_rows(uint8_t *to, const uint8_t *from, int stride, size_t width, uint32_t rows) {
    for (uint32_t y = 0; y < rows; y++) memcpy(to + y * width, from + (ptrdiff_t)y * stride, width);
}

/// Sends `frame` as two planes, brightness and tint. Takes it from the chip first where it is there.
static void show(AVFrame *frame) {
    int64_t at = frame->pts;
    if (frame->format == AV_PIX_FMT_VIDEOTOOLBOX) {
        av_frame_unref(it.plain_frame);
        if (av_hwframe_transfer_data(it.plain_frame, frame, 0) < 0 || av_frame_copy_props(it.plain_frame, frame) < 0)
            return;
        frame = it.plain_frame;
    }
    Shape shape = {0};
    describe(frame, &shape);
    AVRational pixel = av_guess_sample_aspect_ratio(it.format, it.picture.stream, frame);
    drawn_size(frame->width, frame->height, pixel, &shape.width, &shape.height);
    shape.turn = turned(it.picture.stream);

    const AVPixFmtDescriptor *about = av_pix_fmt_desc_get(frame->format);
    if (!about || frame->width < 2 || frame->height < 2) return;
    int deep = !it.plain && about->comp[0].depth > 8 && is_hdr(frame);
    int full = frame->color_range == AVCOL_RANGE_JPEG || frame->format == AV_PIX_FMT_YUVJ420P ||
               frame->format == AV_PIX_FMT_YUVJ422P || frame->format == AV_PIX_FMT_YUVJ444P;
    enum AVPixelFormat to = deep ? AV_PIX_FMT_P010 : AV_PIX_FMT_NV12;
    shape.format = (deep ? 2 : 0) + (full ? 1 : 0);

    size_t row = (size_t)shape.width * (deep ? 2 : 1);
    size_t len = row * shape.height + row * (shape.height / 2);
    // Room past the end, as the scaler may write whole blocks.
    if (it.pixels_len < len + 64) {
        av_freep(&it.pixels);
        it.pixels_len = len + 64;
        it.pixels = av_malloc(it.pixels_len);
        if (!it.pixels) fail("out of memory");
    }
    uint8_t *planes[4] = {it.pixels, it.pixels + row * shape.height};
    int same = (frame->width & ~1) == (int)shape.width && (frame->height & ~1) == (int)shape.height;
    if (frame->format == to && same) {
        copy_rows(planes[0], frame->data[0], frame->linesize[0], row, shape.height);
        copy_rows(planes[1], frame->data[1], frame->linesize[1], row, shape.height / 2);
    } else {
        int wide = same ? (int)shape.width : frame->width, high = same ? (int)shape.height : frame->height;
        it.scale = sws_getCachedContext(it.scale, wide, high, frame->format, shape.width, shape.height, to,
                                        SWS_BILINEAR, NULL, NULL, NULL);
        if (!it.scale) return;
        int spaces[] = {SWS_CS_ITU601, SWS_CS_ITU709, SWS_CS_BT2020};
        const int *matrix = sws_getCoefficients(spaces[shape.matrix]);
        sws_setColorspaceDetails(it.scale, matrix, full, matrix, full, 0, 1 << 16, 1 << 16);
        int strides[4] = {(int)row, (int)row};
        if (sws_scale(it.scale, (const uint8_t *const *)frame->data, frame->linesize, 0, high, planes, strides) <= 0)
            return;
    }
    Head head = {FRAME, it.serial, at, 0, sizeof shape + len};
    write_all(&head, sizeof head);
    write_all(&shape, sizeof shape);
    write_all(it.pixels, len);
    it.last_word = now_ms();
    it.picture.sent++;
}

/// Shows a decoded frame, or keeps it back while the one asked for may be a later one.
static void decoded_picture(AVFrame *frame) {
    if (!it.shown++) {
        char word[160];
        int chip = frame->format == AV_PIX_FMT_VIDEOTOOLBOX && frame->hw_frames_ctx;
        int format = chip ? ((AVHWFramesContext *)frame->hw_frames_ctx->data)->sw_format : frame->format;
        const char *kind = av_get_pix_fmt_name(format);
        snprintf(word, sizeof word, "%s %dx%d %s%s, %s", avcodec_get_name(it.picture.codec->codec_id), frame->width,
                 frame->height, kind ? kind : "?", is_hdr(frame) ? " hdr" : "", chip ? "on the chip" : "in software");
        tell(SAYS, word);
    }
    // Kept in the frame, which may be shown later than the next is decoded.
    int64_t at = frame->pts = due_at(frame);
    if (it.start < 0) starts_at(at);
    if (it.exact && at <= it.target) {
        av_frame_unref(it.kept);
        av_frame_move_ref(it.kept, frame);
        return;
    }
    it.exact = 0;
    if (it.kept->buf[0]) {
        show(it.kept);
        av_frame_unref(it.kept);
    }
    show(frame);
}

static void do_seek(void);

/// Starts again without the chip, where that has given nothing.
static int give_up_hardware(void) {
    if (!it.chip || it.shown) return 0;
    it.no_hardware = 1;
    tell(SAYS, "the chip would not decode it");
    if (open_track(&it.picture)) fail("no decoder for its picture");
    it.seek_to = it.target;
    it.seek_exact = 1;
    it.moved = 1;
    do_seek();
    return 1;
}

/// Decodes until one frame is out, or a packet more is wanted.
static void decode_picture(void) {
    Track *track = &it.picture;
    for (;;) {
        int got = avcodec_receive_frame(track->codec, it.frame);
        if (got >= 0) {
            track->errors = 0;
            // Not one for the chip after all, and software wants every core.
            if (it.frame->format != AV_PIX_FMT_VIDEOTOOLBOX && give_up_hardware()) return;
            decoded_picture(it.frame);
            av_frame_unref(it.frame);
            return;
        }
        if (got == AVERROR_EOF) {
            if (!it.shown && give_up_hardware()) return;
            if (it.start < 0) starts_at(it.target);
            if (it.kept->buf[0]) {
                show(it.kept);
                av_frame_unref(it.kept);
            }
            if (!it.shown) fail("no picture it can decode");
            track->done = 1;
            say(END, HAS_PICTURE, 0, NULL, 0);
            return;
        }
        if (got != AVERROR(EAGAIN) && ++track->errors > BROKEN_AFTER && !it.shown) fail("a broken picture");
        AVPacket *packet = pop(&track->queue);
        if (!packet && !it.ended) return;
        int sent = avcodec_send_packet(track->codec, packet);
        if (!packet && sent < 0 && sent != AVERROR_EOF) track->errors++;
        av_packet_free(&packet);
        if (sent < 0 && sent != AVERROR(EAGAIN) && sent != AVERROR_EOF) {
            if (++track->errors >= 3 && give_up_hardware()) return;
            if (track->errors > BROKEN_AFTER && !it.shown) fail("a broken picture");
        }
        beat();
        struct pollfd in = {0, POLLIN, 0};
        if (poll(&in, 1, 0) > 0) return;
    }
}

static void send_sound(const float *samples, int64_t count) {
    if (count <= 0) return;
    say(SOUND, it.sound.sent, 0, samples, count * FRAME_BYTES);
    it.sound.sent += count;
}

/// Sends what is owed from before, a piece at a time. Whether there was any.
static int send_late(void) {
    static const float quiet[4096 * 2];
    if (it.silence > 0) {
        int64_t run = FFMIN(it.silence, 4096);
        send_sound(quiet, run);
        it.silence -= run;
        return 1;
    }
    if (!it.late) return 0;
    send_sound(it.late_from, it.late_count);
    av_freep(&it.late);
    return 1;
}

/// Keeps for sending what of a decoded run falls after `start`, and silence for what is missing before it.
static void decoded_sound(AVFrame *frame) {
    int same = it.resample && it.sample_format == frame->format && it.sample_rate == frame->sample_rate &&
               !av_channel_layout_compare(&it.layout, &frame->ch_layout);
    if (!same) {
        swr_free(&it.resample);
        av_channel_layout_uninit(&it.layout);
        AVChannelLayout both = AV_CHANNEL_LAYOUT_STEREO, from = {0};
        if (frame->ch_layout.order == AV_CHANNEL_ORDER_UNSPEC)
            av_channel_layout_default(&from, frame->ch_layout.nb_channels);
        else if (av_channel_layout_copy(&from, &frame->ch_layout) < 0) return;
        int made = swr_alloc_set_opts2(&it.resample, &both, AV_SAMPLE_FMT_FLT, RATE, &from, frame->format,
                                       frame->sample_rate, 0, NULL);
        av_channel_layout_uninit(&from);
        if (made < 0 || swr_init(it.resample) < 0) {
            swr_free(&it.resample);
            it.sound.errors++;
            return;
        }
        it.sample_format = frame->format;
        it.sample_rate = frame->sample_rate;
        av_channel_layout_copy(&it.layout, &frame->ch_layout);
    }
    int room = swr_get_out_samples(it.resample, frame->nb_samples);
    if (room <= 0 || room > 10 * RATE) return;
    float *out = av_malloc((size_t)room * FRAME_BYTES);
    if (!out) fail("out of memory");
    int count = swr_convert(it.resample, (uint8_t *[]){(uint8_t *)out}, room, (const uint8_t **)frame->extended_data,
                            frame->nb_samples);
    int64_t skip = 0;
    if (count > 0 && frame->best_effort_timestamp != AV_NOPTS_VALUE) {
        int64_t at = time_of(frame->best_effort_timestamp, it.sound.stream);
        // No file is a year long, and no sum below overflows.
        at = av_clip64(at, -MOST_TIME, MOST_TIME);
        int64_t off = av_rescale(at - it.start, RATE, AV_TIME_BASE) - it.sound.sent;
        // Stamps are rounded, so a little off is no gap.
        int slack = it.sound.sent ? RATE / 20 : 0;
        // So long a gap, or one past the end, is a broken stamp.
        int past = it.duration > 0 && at > it.duration + AV_TIME_BASE;
        if (off > slack && off < MOST_GAP && !past) it.silence = off;
        else if (off < -slack) skip = -off;
    }
    if (skip >= count) {
        av_free(out);
        return;
    }
    it.late = out;
    it.late_from = out + skip * 2;
    it.late_count = count - skip;
}

static void decode_sound(void) {
    Track *track = &it.sound;
    for (;;) {
        if (send_late()) return;
        int got = avcodec_receive_frame(track->codec, it.frame);
        if (got >= 0) {
            decoded_sound(it.frame);
            av_frame_unref(it.frame);
            continue;
        }
        if (got == AVERROR_EOF) {
            track->done = 1;
            say(END, HAS_SOUND, 0, NULL, 0);
            return;
        }
        AVPacket *packet = pop(&track->queue);
        if (!packet && !it.ended) return;
        avcodec_send_packet(track->codec, packet);
        av_packet_free(&packet);
        beat();
    }
}

static void do_seek(void) {
    it.seek_asked = 0;
    it.serial = it.next_serial;
    int64_t last = it.duration > 0 ? it.duration : MOST_TIME;
    it.target = av_clip64(it.seek_to, 0, last);
    it.exact = it.seek_exact && it.picture.stream;
    it.ended = 0;
    it.last_at = INT64_MIN;
    it.silence = 0;
    av_freep(&it.late);
    it.picture.sent = it.sound.sent = 0;
    it.picture.done = !it.picture.stream;
    it.sound.done = !it.sound.stream;
    drop_all(&it.picture.queue);
    drop_all(&it.sound.queue);
    av_frame_unref(it.kept);
    if (it.picture.codec) avcodec_flush_buffers(it.picture.codec);
    if (it.sound.codec) avcodec_flush_buffers(it.sound.codec);
    swr_free(&it.resample);

    int64_t to = it.target + it.base;
    int stream = it.picture.stream ? it.picture.stream->index : -1;
    int64_t stamp = stream < 0 ? to : av_rescale_q(to, AV_TIME_BASE_Q, it.picture.stream->time_base);
    // A file just opened is at its start already.
    int there = !it.moved && !it.target;
    it.moved = 1;
    if (!there && avformat_seek_file(it.format, stream, INT64_MIN, stamp, stamp, 0) < 0 &&
        avformat_seek_file(it.format, -1, INT64_MIN, it.base, INT64_MAX, 0) < 0)
        tell(SAYS, "it would not seek");
    it.start = -1;
    if (it.exact || !it.picture.stream) starts_at(it.target);
}

static int is_dry(const Track *track) {
    return !track->done && !track->queue.first && !it.ended;
}

static void run(void) {
    // Nothing is read till it is told where from: a seek lets go of what was.
    while (!it.seek_asked) listen_to_app(1);
    for (;;) {
        listen_to_app(0);
        if (it.seek_asked) do_seek();
        int wants_picture = !it.picture.done && it.picture.sent < it.picture.allowed;
        // What plays first says where the sound starts.
        int wants_sound = !it.sound.done && it.sound.sent < it.sound.allowed && it.start >= 0;
        int64_t held = it.picture.queue.bytes + it.sound.queue.bytes;
        if (wants_picture && !is_dry(&it.picture)) decode_picture();
        else if (wants_sound && !is_dry(&it.sound)) decode_sound();
        else if ((wants_picture || wants_sound) && held < MOST_BYTES && !it.ended) read_packet();
        else if (!it.ended && held < AHEAD_BYTES &&
                 it.picture.queue.count + it.sound.queue.count < AHEAD_PACKETS)
            read_packet();
        else listen_to_app(1);
        if (wants_picture || wants_sound) beat();
    }
}

/// Ends with the app even where a broken file keeps a decoder turning for good.
static void *watch_parent(void *parent) {
    while (getppid() == (pid_t)(intptr_t)parent) sleep(2);
    _exit(0);
}

#ifdef __APPLE__
// What decoding on the chip asks of the system, and nothing of the reader's: no
// file of theirs, no network, no other program.
static const char sandbox[] =
    "(version 1)(deny default (with no-log))"
    "(allow signal (target self))"
    "(allow process-info* (target self))"
    "(allow sysctl-read)"
    "(allow file-read-metadata)"
    "(allow file-read* file-map-executable"
    " (subpath \"/System/Library\") (subpath \"/usr/lib\") (subpath \"/Library/Apple/System/Library\")"
    " (subpath \"/System/Cryptexes\") (subpath \"/System/Volumes/Preboot/Cryptexes\")"
    " (subpath \"/Library/Video/Plug-Ins\") (subpath \"/Library/GPUBundles\"))"
    "(allow file-read-data (literal \"/dev/null\") (literal \"/dev/random\") (literal \"/dev/urandom\")"
    " (literal \"/Library/Preferences/com.apple.security.plist\"))"
    "(allow mach-lookup (xpc-service-name \"com.apple.coremedia.videodecoder\")"
    " (global-name \"com.apple.coremedia.videodecoder\")"
    " (xpc-service-name-regex #\"\\.apple-extension-service$\")"
    " (global-name \"com.apple.trustd.agent\") (global-name \"com.apple.logd\")"
    " (global-name \"com.apple.system.logger\") (global-name \"com.apple.system.notification_center\")"
    " (global-name \"com.apple.gpumemd.source\") (global-name \"com.apple.PowerManagement.control\")"
    " (global-name \"com.apple.CARenderServer\"))"
    "(allow ipc-posix-shm-read-data (ipc-posix-name \"apple.shm.notification_center\"))"
    "(allow iokit-open (iokit-connection \"IOAccelerator\")"
    " (iokit-user-client-class \"IOAccelerationUserClient\") (iokit-user-client-class \"IOSurfaceRootUserClient\")"
    " (iokit-user-client-class \"IOSurfaceSendRight\") (iokit-user-client-class \"AppleIntelMEUserClient\")"
    " (iokit-user-client-class \"AppleSNBFBUserClient\") (iokit-user-client-class \"AGPMClient\")"
    " (iokit-user-client-class \"AppleMGPUPowerControlClient\")"
    " (iokit-user-client-class \"IOSurfaceAcceleratorParavirtClient\")"
    " (iokit-user-client-class \"AppleVideoToolboxParavirtualizationUserClient\"))";

static void shut_in(void) {
    // Loads what it needs while it still can.
    ask_chip();
    char *why = NULL;
    if (sandbox_init(sandbox, 0, &why) != 0) fail(why ? why : "no sandbox");
#ifdef TRY_SANDBOX
    // For a test alone: each of these has to be refused.
    struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons(443), .sin_addr.s_addr = htonl(0x01010101)};
    int line = socket(AF_INET, SOCK_STREAM, 0);
    if (line >= 0 && connect(line, (struct sockaddr *)&to, sizeof to) == 0) fail("it reached the network");
    if (open("/etc/hosts", O_RDONLY) >= 0) fail("it read a file");
    if (open("/tmp/dray-media-try", O_WRONLY | O_CREAT, 0600) >= 0) fail("it wrote a file");
    if (fork() >= 0) fail("it started a program");
#endif
}
#else
static void shut_in(void) {}
#endif

int main(int count, char **given) {
    signal(SIGPIPE, SIG_IGN);
    for (int fd = 3; fd < 1024; fd++) close(fd);
    if (count < 3) return 2;
    it.len = strtoll(given[1], NULL, 10);
    it.scan = strtoll(given[2], NULL, 10);
    it.plain = count > 3 && !strcmp(given[3], "plain");
    it.picture.queue.last = &it.picture.queue.first;
    it.sound.queue.last = &it.sound.queue.first;
    it.start = -1;
    av_log_set_level(AV_LOG_QUIET);
    av_max_alloc(512 << 20);
    it.frame = av_frame_alloc();
    it.plain_frame = av_frame_alloc();
    it.kept = av_frame_alloc();
    if (!it.frame || !it.plain_frame || !it.kept) return 1;
    pthread_t watch;
    pthread_create(&watch, NULL, watch_parent, (void *)(intptr_t)getppid());
#ifdef __APPLE__
    av_hwdevice_ctx_create(&it.hardware, AV_HWDEVICE_TYPE_VIDEOTOOLBOX, NULL, NULL, 0);
    // A virtual Mac asks the one it runs on, which may never answer.
    int guest = 0;
    size_t size = sizeof guest;
    it.no_hardware = sysctlbyname("kern.hv_vmm_present", &guest, &size, NULL, 0) == 0 && guest;
#endif
    shut_in();
    open_file();
    run();
}
