// Linux epoll HTTP-FLV load generator (C++20).
// Build: g++ -O3 -std=c++20 -static -pthread -o loadgen-cpp loadgen.cpp
#include <arpa/inet.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>`r`n#include <string_view>
#include <thread>
#include <vector>

using Clock = std::chrono::steady_clock;
static long now_ms() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
               Clock::now().time_since_epoch())
        .count();
}

enum State { IDLE = 0, CONNECT = 1, READ = 2, HOLD = 3 };
struct Conn {
    int fd = -1;
    State state = IDLE;
    long deadline = 0;
};

static bool split_target(const std::string& raw, std::string& host,
                         std::string& port, std::string& path) {
    auto slash = raw.rfind('/');
    std::string authority = raw;
    std::string app = "live";
    if (slash != std::string::npos) {
        authority = raw.substr(0, slash);
        app = raw.substr(slash + 1);
    }
    auto colon = authority.rfind(':');
    if (colon == std::string::npos) return false;
    host = authority.substr(0, colon);
    port = authority.substr(colon + 1);
    path = "/flv/" + app + "/test.flv";
    return true;
}

int main(int argc, char** argv) {
    int n = 10000, seconds = 10, ramp_ms = 0;
    std::string target = "127.0.0.1:8180/live";
    for (int i = 1; i < argc; ++i) {
        if (!std::strcmp(argv[i], "-n") && i + 1 < argc) n = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "-seconds") && i + 1 < argc) seconds = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "-target") && i + 1 < argc) target = argv[++i];
        else if (!std::strcmp(argv[i], "-ramp") && i + 1 < argc) ramp_ms = std::atoi(argv[++i]);
    }
    std::string host, port, path;
    if (!split_target(target, host, port, path)) return 2;

    addrinfo hints{};
    hints.ai_socktype = SOCK_STREAM;
    addrinfo* res = nullptr;
    if (getaddrinfo(host.c_str(), port.c_str(), &hints, &res) != 0 || !res) return 2;

    int ep = epoll_create1(0);
    std::vector<Conn> cs(static_cast<size_t>(n));
    long start = now_ms();
    int launched = 0, ok = 0, failed = 0;

    for (int i = 0; i < n; ++i) {
        if (ramp_ms > 0) {
            long due = start + static_cast<long>(i) * ramp_ms / n;
            long wait = due - now_ms();
            if (wait > 0) std::this_thread::sleep_for(std::chrono::milliseconds(wait));
        }
        int fd = socket(res->ai_family, res->ai_socktype | SOCK_NONBLOCK, 0);
        if (fd < 0) { ++failed; continue; }
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        int rc = connect(fd, res->ai_addr, res->ai_addrlen);
        if (rc != 0 && errno != EINPROGRESS) {
            close(fd);
            ++failed;
            continue;
        }
        Conn& c = cs[static_cast<size_t>(i)];
        c.fd = fd;
        c.state = CONNECT;
        c.deadline = now_ms() + 5000;
        epoll_event ev{};
        ev.events = EPOLLOUT;
        ev.data.u32 = static_cast<uint32_t>(i);
        epoll_ctl(ep, EPOLL_CTL_ADD, fd, &ev);
        ++launched;
    }

    std::vector<epoll_event> events(1024);
    int active = launched;
    while (active > 0) {
        int k = epoll_wait(ep, events.data(), static_cast<int>(events.size()), 50);
        long t = now_ms();
        for (int j = 0; j < k; ++j) {
            Conn& c = cs[events[static_cast<size_t>(j)].data.u32];
            int fd = c.fd;
            if (c.state == CONNECT) {
                int err = 0;
                socklen_t len = sizeof(err);
                getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &len);
                if (err) { ++failed; close(fd); c.state = IDLE; --active; continue; }
                std::string req = "GET " + path + " HTTP/1.1\r\nHost: " + host +
                                  ":" + port + "\r\nConnection: close\r\n\r\n";
                send(fd, req.data(), req.size(), MSG_NOSIGNAL);
                c.state = READ;
                epoll_event ev{};
                ev.events = EPOLLIN;
                ev.data.u32 = events[static_cast<size_t>(j)].data.u32;
                epoll_ctl(ep, EPOLL_CTL_MOD, fd, &ev);
            } else if (c.state == READ) {
                char buf[4096];
                int r = static_cast<int>(recv(fd, buf, sizeof(buf), 0));
                if (r > 0 && std::string_view(buf, static_cast<size_t>(r)).find("FLV") != std::string_view::npos) {
                    ++ok;
                    c.state = HOLD;
                    c.deadline = t + static_cast<long>(seconds) * 1000;
                    epoll_ctl(ep, EPOLL_CTL_DEL, fd, nullptr);
                } else if (r == 0 || (r < 0 && errno != EAGAIN && errno != EWOULDBLOCK)) {
                    ++failed;
                    close(fd);
                    c.state = IDLE;
                    --active;
                }
            }
            if (c.state != HOLD && t > c.deadline) {
                ++failed;
                close(fd);
                c.state = IDLE;
                --active;
            }
        }
        for (auto& c : cs) {
            if (c.state == HOLD && t >= c.deadline) {
                close(c.fd);
                c.state = IDLE;
                --active;
            }
        }
    }
    for (auto& c : cs) {
        if (c.state != IDLE) { close(c.fd); c.state = IDLE; ++failed; --active; }
    }
    printf("viewers=%d ok=%d failed=%d elapsed=%.2fs target=%s\n", n, ok, failed,
           (now_ms() - start) / 1000.0, target.c_str());
    close(ep);
    freeaddrinfo(res);
    return failed > 0 ? 1 : 0;
}
