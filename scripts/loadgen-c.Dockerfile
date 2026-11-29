FROM gcc:13-bookworm AS build
COPY scripts/loadgen.c /src/loadgen.c
RUN gcc -O3 -static -pthread -o /loadgen /src/loadgen.c

FROM scratch
COPY --from=build /loadgen /loadgen
ENTRYPOINT ["/loadgen"]
