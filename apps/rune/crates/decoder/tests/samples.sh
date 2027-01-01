#!/usr/bin/env bash
# A short file of each kind the program is for, and some it must refuse, made
# by the machine's own ffmpeg.
#
#   samples.sh <dir>
set -euo pipefail
mkdir -p "$1"
cd "$1"
make() { ffmpeg -nostdin -v error -y "$@"; }
picture=(-f lavfi -i "testsrc2=size=640x360:rate=24:duration=3")
red=(-f lavfi -i "color=c=red:size=640x360:rate=24:duration=3")
sound=(-f lavfi -i "sine=frequency=440:sample_rate=44100:duration=3")
h264=(-c:v libx264 -pix_fmt yuv420p)
hevc=(-c:v libx265 -x265-params log-level=error)
vp9=(-c:v libvpx-vp9 -deadline realtime -cpu-used 8)
av1=(-c:v libsvtav1 -preset 12 -pix_fmt yuv420p)
export SVT_LOG=1

make "${picture[@]}" "${sound[@]}" "${h264[@]}" -c:a aac h264-aac.mkv
make "${picture[@]}" "${sound[@]}" "${h264[@]}" -c:a libmp3lame h264-mp3.avi
make "${picture[@]}" "${sound[@]}" "${hevc[@]}" -pix_fmt yuv420p -tag:v hev1 -c:a aac hevc-hev1.mp4
make "${picture[@]}" "${sound[@]}" "${hevc[@]}" -pix_fmt yuv420p -c:a flac hevc-flac.mkv
make "${picture[@]}" "${sound[@]}" "${vp9[@]}" -c:a aac vp9-aac.mp4
make "${picture[@]}" "${sound[@]}" "${vp9[@]}" -c:a libopus vp9-opus.webm
make "${picture[@]}" "${vp9[@]}" vp9-silent.webm
make "${picture[@]}" "${sound[@]}" -c:v libvpx -deadline realtime -cpu-used 8 -c:a vorbis -ac 2 -strict experimental vp8-vorbis.webm
make "${picture[@]}" "${sound[@]}" "${av1[@]}" -c:a aac av1-aac.mp4
make "${picture[@]}" "${sound[@]}" "${av1[@]}" -c:a libopus av1-opus.webm
make "${picture[@]}" "${sound[@]}" -c:v mpeg4 -vtag xvid -c:a libmp3lame xvid-mp3.avi
make "${picture[@]}" "${sound[@]}" -c:v mjpeg -pix_fmt yuvj420p -c:a pcm_s16le mjpeg-pcm.avi
make "${red[@]}" "${h264[@]}" red-h264.mkv
make "${red[@]}" "${hevc[@]}" -pix_fmt yuv420p -tag:v hev1 red-hevc.mp4
make "${red[@]}" "${vp9[@]}" red-vp9.webm
make "${red[@]}" "${av1[@]}" red-av1.mp4
make "${picture[@]}" -c:v libx265 -pix_fmt yuv420p10le -tag:v hev1 \
  -x265-params log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc deep-hevc.mp4
# As much in a second as a camera gives, and frames of several MB: noise is what keeps them large.
noisy() { echo -f lavfi -i "testsrc2=size=$1:rate=$2:duration=3,noise=alls=$3:allf=t"; }
make $(noisy 1920x1080 60 24) "${sound[@]}" "${av1[@]}" -b:v 14M -c:a aac big-av1.mp4
make $(noisy 1920x1080 60 24) "${sound[@]}" "${vp9[@]}" -row-mt 1 -b:v 14M -pix_fmt yuv420p -c:a aac big-vp9.mp4
make $(noisy 3840x2160 4 40) "${sound[@]}" "${h264[@]}" -preset ultrafast -qp 22 -g 4 -c:a aac big-h264.mkv
make -f lavfi -i "testsrc2=size=9600x1080:rate=8:duration=3" "${h264[@]}" -preset ultrafast -g 8 wide-silent.mkv
# The same pictures in a file that says when each is due, and in one that does not.
make "${picture[@]}" "${sound[@]}" "${h264[@]}" -g 24 -bf 3 -c:a libmp3lame twin-h264.mkv
make -i twin-h264.mkv -c copy -bsf:v h264_mp4toannexb twin-h264.avi
make "${picture[@]}" "${sound[@]}" -c:v libx265 -x265-params log-level=error:keyint=24 -pix_fmt yuv420p \
  -c:a libmp3lame twin-hevc.mkv
make -i twin-hevc.mkv -c copy -bsf:v hevc_mp4toannexb -vtag HEVC twin-hevc.avi
for kind in mkv avi; do
  make "${picture[@]}" "${sound[@]}" -c:v mpeg4 -vtag xvid -g 24 -bf 2 -c:a libmp3lame "twin-xvid.$kind"
done
make -display_rotation 90 -i hevc-hev1.mp4 -c copy turned-hevc.mp4
make "${sound[@]}" -c:a aac sound-aac.mkv
make "${sound[@]}" -c:a libmp3lame sound-mp3.avi
make "${sound[@]}" -c:a libopus sound-opus.webm
# It runs on with no length in it, as a browser's own recordings do.
make "${picture[@]}" "${vp9[@]}" -f webm -live 1 - > unsaid-vp9.webm
head -c 40000 /dev/urandom > broken-noise.mp4
head -c 30000 vp9-opus.webm | tail -c 29000 > broken-headless.webm
: > broken-empty.avi
