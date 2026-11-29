FROM scratch
COPY stress_linux_amd64 /stress
ENTRYPOINT ["/stress"]
