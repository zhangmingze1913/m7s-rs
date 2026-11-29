// Minimal HTTP-FLV load generator for K8s pods.
// Usage: loadgen -n 10000 -seconds 25 -target m7s:8180/live -ramp 20000
package main

import (
	"bufio"
	"bytes"
	"flag"
	"fmt"
	"net"
	"os"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

func main() {
	n := flag.Int("n", 1000, "connections")
	seconds := flag.Int("seconds", 10, "hold seconds")
	target := flag.String("target", "127.0.0.1:8180/live", "host:port/app")
	rampMs := flag.Int("ramp", 0, "ramp milliseconds")
	name := flag.String("name", "test", "stream name template, %d replaced")
	streams := flag.Int("streams", 0, "distinct streams (round-robin)")
	flag.Parse()

	hostPort, app := splitTarget(*target)
	var ok, failed int64
	var wg sync.WaitGroup
	start := time.Now()

	for i := 0; i < *n; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			if *rampMs > 0 {
				delay := time.Duration(int64(i) * int64(*rampMs) * int64(time.Millisecond) / int64(*n))
				time.Sleep(delay)
			}
			idx := i
			if *streams > 0 {
				idx = i % *streams
			}
			nm := strings.ReplaceAll(*name, "%d", strconv.Itoa(idx))
			path := "/flv/" + app + "/" + nm + ".flv"
			conn, err := net.DialTimeout("tcp", hostPort, 5*time.Second)
			if err != nil {
				atomic.AddInt64(&failed, 1)
				return
			}
			defer conn.Close()
			_ = conn.SetDeadline(time.Now().Add(10 * time.Second))
			req := fmt.Sprintf("GET %s HTTP/1.1\r\nHost: %s\r\nConnection: close\r\n\r\n", path, hostPort)
			if _, err := conn.Write([]byte(req)); err != nil {
				atomic.AddInt64(&failed, 1)
				return
			}
			r := bufio.NewReaderSize(conn, 4096)
			buf := make([]byte, 4096)
			got := false
			for j := 0; j < 8; j++ {
				k, err := r.Read(buf)
				if k > 0 && bytes.Contains(buf[:k], []byte("FLV")) {
					got = true
					break
				}
				if err != nil {
					break
				}
			}
			if !got {
				atomic.AddInt64(&failed, 1)
				return
			}
			atomic.AddInt64(&ok, 1)
			// Keep reading: real FLV players drain the socket. A client that
			// stops after the header only fills TCP/hub buffers.
			deadline := time.Now().Add(time.Duration(*seconds) * time.Second)
			for time.Now().Before(deadline) {
				_ = conn.SetReadDeadline(time.Now().Add(time.Second))
				if _, err := r.Read(buf); err != nil {
					if ne, isTimeout := err.(net.Error); isTimeout && ne.Timeout() {
						continue
					}
					break
				}
			}
		}(i)
	}
	wg.Wait()
	fmt.Printf("viewers=%d ok=%d failed=%d elapsed=%.2fs target=%s\n",
		*n, ok, failed, time.Since(start).Seconds(), *target)
	if failed > 0 {
		os.Exit(1)
	}
}

func splitTarget(t string) (string, string) {
	for i := len(t) - 1; i >= 0; i-- {
		if t[i] == '/' {
			return t[:i], t[i+1:]
		}
	}
	return t, "live"
}
