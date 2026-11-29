FROM gcc:13-bookworm AS build
COPY scripts/loadgen.cpp /src/loadgen.cpp
RUN g++ -O3 -std=c++20 -static -pthread -o /loadgen /src/loadgen.cpp

FROM scratch
COPY --from=build /loadgen /loadgen
ENTRYPOINT ["/loadgen"]
