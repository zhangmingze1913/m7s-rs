FROM scratch
COPY loadgen-linux /loadgen
ENTRYPOINT ["/loadgen"]
