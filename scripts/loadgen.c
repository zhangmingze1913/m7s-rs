// Linux epoll HTTP-FLV load generator (C).
// Build: gcc -O3 -static -pthread -o loadgen-c loadgen.c
// Usage: loadgen-c -n 20000 -seconds 25 -target m7s:8180/live -ramp 20000
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

enum state { ST_CONNECT = 1, ST_READ = 2, ST_HOLD = 3 };

struct conn {
    int fd;
    int state;
    long deadline_ms;
    int ok;
    char buf[4096];
};

static long now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * 1000L + ts.tv_nsec / 1000000L;
}

static int set_nonblock(int fd) {
    int flags = fcntl(fd, F_GETFL, 0);
    return fcntl(fd, F_SETFL, flags | O_NONBLOCK);
}

static int send_get(int fd, const char *host, const char *path) {
    char req[512];
    int n = snprintf(req, sizeof(req),
                     "GET %s HTTP/1.1\r\nHost: %s\r\nConnection: close\r\n\r\n",
                     path, host);
    return (int)send(fd, req, (size_t)n, MSG_NOSIGNAL);
}

int main(int argc, char **argv) {
    int n = 10000;
    int seconds = 10;
    int ramp_ms = 0;
    char *target = "127.0.0.1:8180/live";
    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "-n") && i + 1 < argc) n = atoi(argv[++i]);
        else if (!strcmp(argv[i], "-seconds") && i + 1 < argc) seconds = atoi(argv[++i]);
        else if (!strcmp(argv[i], "-target") && i + 1 < argc) target = argv[++i];
        else if (!strcmp(argv[i], "-ramp") && i + 1 < argc) ramp_ms = atoi(argv[++i]);
    }

    char host[256];
    char app[128] = "live";
    snprintf(host, sizeof(host), "%s", target);
    char *slash = strchr(host, '/');
    if (slash) {
        *slash = '\0';
        snprintf(app, sizeof(app), "%s", slash + 1);
    }
    char *colon = strrchr(host, ':');
    char *port = "8180";
    if (colon) {
        *colon = '\0';
        port = colon + 1;
    }
    char path[256];
    snprintf(path, sizeof(path), "/flv/%s/test.flv", app);

    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_family = AF_UNSPEC;
    if (getaddrinfo(host, port, &hints, &res) != 0 || !res) {
        fprintf(stderr, "resolve %s:%s failed\n", host, port);
        return 2;
    }

    int ep = epoll_create1(0);
    if (ep < 0) { perror("epoll"); return 2; }
    struct conn *cs = calloc((size_t)n, sizeof(*cs));
    if (!cs) { perror("calloc"); return 2; }

    long start = now_ms();
    int launched = 0, ok = 0, failed = 0;
    for (int i = 0; i < n; i++) {
        if (ramp_ms > 0) {
            long due = start + (long)i * ramp_ms / n;
            long wait = due - now_ms();
            if (wait > 0) usleep((useconds_t)wait * 1000);
        }
        int fd = socket(res->ai_family, res->ai_socktype | SOCK_NONBLOCK, 0);
        if (fd < 0) { failed++; continue; }
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        int rc = connect(fd, res->ai_addr, res->ai_addrlen);
        struct epoll_event ev = {0};
        ev.data.ptr = &cs[i];
        ev.events = EPOLLOUT;
        cs[i].fd = fd;
        cs[i].deadline_ms = now_ms() + 5000;
        if (rc == 0) {
            ev.events = EPOLLIN;
            send_get(fd, host, path);
            cs[i].state = ST_READ;
        } else if (errno == EINPROGRESS) {
            cs[i].state = ST_CONNECT;
        } else {
            close(fd);
            cs[i].state = 0;
            failed++;
            continue;
        }
        epoll_ctl(ep, EPOLL_CTL_ADD, fd, &ev);
        launched++;
    }

    struct epoll_event events[1024];
    int active = launched;
    while (active > 0) {
        int k = epoll_wait(ep, events, 1024, 50);
        long t = now_ms();
        for (int i = 0; i < k; i++) {
            struct conn *c = events[i].data.ptr;
            int fd = c->fd;
            if (c->state == ST_CONNECT) {
                int err = 0;
                socklen_t len = sizeof(err);
                getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &len);
                if (err) { failed++; close(fd); active--; continue; }
                send_get(fd, host, path);
                c->state = ST_READ;
                struct epoll_event ev = {.events = EPOLLIN, .data.ptr = c};
                epoll_ctl(ep, EPOLL_CTL_MOD, fd, &ev);
            } else if (c->state == ST_READ) {
                int r = (int)recv(fd, c->buf, sizeof(c->buf), 0);
                if (r > 0 && memmem(c->buf, (size_t)r, "FLV", 3)) {
                    ok++;
                    c->state = ST_HOLD;
                    c->deadline_ms = t + (long)seconds * 1000;
                    struct epoll_event ev = {.events = 0, .data.ptr = c};
                    epoll_ctl(ep, EPOLL_CTL_MOD, fd, &ev);
                } else if (r == 0 || (r < 0 && errno != EAGAIN && errno != EWOULDBLOCK)) {
                    failed++;
                    close(fd);
                    active--;
                    continue;
                }
            }
            if (c->state != ST_HOLD && t > c->deadline_ms) {
                failed++;
                close(fd);
                active--;
            }
        }
        for (int fd = 0; fd < n; fd++) {
            if (cs[fd].state == ST_HOLD && t >= cs[fd].deadline_ms) {
                close(fd);
                active--;
                cs[fd].state = 0;
            }
        }
    }
    for (int i = 0; i < n; i++) {
        if (cs[i].state != 0) { close(cs[i].fd); cs[i].state = 0; failed++; active--; }
    }
    long elapsed = now_ms() - start;
    printf("viewers=%d ok=%d failed=%d elapsed=%.2fs target=%s\n",
           n, ok, failed, elapsed / 1000.0, target);
    freeaddrinfo(res);
    return failed > 0 ? 1 : 0;
}
