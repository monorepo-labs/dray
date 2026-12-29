#define _GNU_SOURCE
// Drives a window as a person would and says when each frame reached the screen.
//
//   cc -O2 -o xbench xbench.c -lX11 -lXdamage -lXfixes -lXext -lXtst
//   xbench <window id> < steps
//
// It works from outside, through X alone, so two apps drawn by different
// engines are timed the same way. Steps, one a line:
//
//   key ctrl+shift+Down      press and release
//   type <ms> <text>         a key every <ms>
//   click <x> <y>            in the window
//   move <x> <y>
//   wheel up|down <n> <ms>   a notch every <ms>
//   watch <x> <y> <w> <h>    hash this part of the window at every frame
//   sleep <ms>
//   mark <word>
//
// `xbench cover` puts a plain window over the whole screen until it is killed.
//
// Out, one a line: "<ms> frame [hash]", "<ms> in", "<ms> mark <word>".
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XShm.h>
#include <X11/keysym.h>
#include <X11/extensions/XTest.h>
#include <X11/extensions/Xdamage.h>
#include <poll.h>
#include <unistd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/shm.h>
#include <time.h>

static Display *d;
static Window w;
static Damage damage;
static int damage_event;
static XShmSegmentInfo shm;
static XImage *image;
static int wx, wy, ww, wh;

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static unsigned long long hash(void) {
  int rx, ry;
  Window child;
  XTranslateCoordinates(d, w, DefaultRootWindow(d), wx, wy, &rx, &ry, &child);
  XShmGetImage(d, DefaultRootWindow(d), image, rx, ry, AllPlanes);
  unsigned long long h = 1469598103934665603ULL;
  for (int y = 0; y < wh; y++) {
    unsigned *row = (unsigned *)(image->data + y * image->bytes_per_line);
    for (int x = 0; x < ww; x++) h = (h ^ (row[x] & 0xffffff)) * 1099511628211ULL;
  }
  return h;
}

static int drain(void) {
  int hit = 0;
  double at = 0;
  while (XPending(d)) {
    XEvent e;
    XNextEvent(d, &e);
    if (e.type != damage_event + XDamageNotify) continue;
    if (!hit) at = now();
    hit = 1;
    XDamageSubtract(d, damage, None, None);
  }
  if (!hit) return 0;
  if (image) printf("%.2f frame %016llx\n", at, hash());
  else printf("%.2f frame\n", at);
  return 1;
}

static void until(double end) {
  struct pollfd fd = {ConnectionNumber(d), POLLIN, 0};
  for (;;) {
    XFlush(d);
    // Hashing waits on X, which can queue the next report where poll won't see it.
    while (drain())
      ;
    double left = end - now();
    if (left <= 0) return;
    struct timespec t = {(time_t)(left / 1000), (long)((left - 1000 * (long)(left / 1000)) * 1e6)};
    ppoll(&fd, 1, &t, NULL);
  }
}

static void stroke(KeySym sym, int down) { XTestFakeKeyEvent(d, XKeysymToKeycode(d, sym), down, 0); }

static void chord(char *keys) {
  KeySym held[8];
  int n = 0;
  for (char *k = strtok(keys, "+"); k && n < 8; k = strtok(NULL, "+")) {
    const char *name = !strcmp(k, "ctrl") ? "Control_L" : !strcmp(k, "shift") ? "Shift_L" : !strcmp(k, "alt") ? "Alt_L" : k;
    held[n++] = XStringToKeysym(name);
  }
  for (int i = 0; i < n; i++) stroke(held[i], 1);
  for (int i = n; i-- > 0;) stroke(held[i], 0);
}

static void said_in(void) {
  XFlush(d);
  printf("%.2f in\n", now());
}

static void point(int x, int y) {
  int rx, ry;
  Window child;
  XTranslateCoordinates(d, w, DefaultRootWindow(d), x, y, &rx, &ry, &child);
  XTestFakeMotionEvent(d, -1, rx, ry, 0);
}

static void press(int button) {
  XTestFakeButtonEvent(d, button, 1, 0);
  XTestFakeButtonEvent(d, button, 0, 0);
}

static void watch(void) {
  if (image) {
    XShmDetach(d, &shm);
    XDestroyImage(image);
    shmdt(shm.shmaddr);
  }
  int s = DefaultScreen(d);
  image = XShmCreateImage(d, DefaultVisual(d, s), DefaultDepth(d, s), ZPixmap, NULL, &shm, ww, wh);
  shm.shmid = shmget(IPC_PRIVATE, image->bytes_per_line * wh, IPC_CREAT | 0600);
  shm.shmaddr = image->data = shmat(shm.shmid, 0, 0);
  XShmAttach(d, &shm);
  XSync(d, 0);
  shmctl(shm.shmid, IPC_RMID, 0);
}

int main(int argc, char **argv) {
  if (argc < 2 || !(d = XOpenDisplay(NULL))) return fprintf(stderr, "xbench <window id>\n"), 1;
  if (!strcmp(argv[1], "cover")) {
    int s = DefaultScreen(d);
    Window over = XCreateSimpleWindow(d, DefaultRootWindow(d), 0, 0, DisplayWidth(d, s), DisplayHeight(d, s), 0, 0, 0x808080);
    XSetWindowAttributes ours = {.override_redirect = True};
    XChangeWindowAttributes(d, over, CWOverrideRedirect, &ours);
    XMapRaised(d, over);
    XFlush(d);
    pause();
  }
  w = strtoul(argv[1], NULL, 0);
  int error, a, b;
  XDamageQueryExtension(d, &damage_event, &error);
  XDamageQueryVersion(d, &a, &b);
  damage = XDamageCreate(d, w, XDamageReportNonEmpty);
  char line[4096], word[4096];
  int n, gap;
  while (fgets(line, sizeof line, stdin)) {
    line[strcspn(line, "\n")] = 0;
    if (sscanf(line, "sleep %d", &gap) == 1) until(now() + gap);
    else if (sscanf(line, "mark %s", word) == 1) printf("%.2f mark %s\n", now(), word);
    else if (sscanf(line, "watch %d %d %d %d", &wx, &wy, &ww, &wh) == 4) watch();
    else if (sscanf(line, "move %d %d", &a, &b) == 2) point(a, b), XFlush(d);
    else if (sscanf(line, "click %d %d", &a, &b) == 2) point(a, b), press(1), said_in();
    else if (sscanf(line, "wheel %s %d %d", word, &n, &gap) == 3) {
      for (double at = now(); n-- > 0; until(at += gap)) press(*word == 'u' ? 4 : 5), said_in();
    } else if (sscanf(line, "key %s", word) == 1) chord(word), said_in();
    else if (sscanf(line, "type %d %n", &gap, &n) == 1) {
      double at = now();
      for (char *c = line + n; *c; c++, until(at += gap)) {
        KeySym sym = *c == ' ' ? XK_space : (KeySym)*c;
        stroke(sym, 1), stroke(sym, 0), said_in();
      }
    } else if (*line) fprintf(stderr, "what is \"%s\"?\n", line);
    drain();
  }
  return 0;
}
