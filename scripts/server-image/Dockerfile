# syntax=docker/dockerfile:1
# The server's image: the server, static (musl), on
# nothing else. Built by scripts/server-image.sh, from a workspace of the
# crates it needs alone, so nothing of the app is fetched or built here.
# Each platform is built on its own (emulated where it is not this
# machine's): ring's C needs a compiler for it.
FROM rust:1.97-alpine AS build
# musl-dev and gcc come with the image (ring needs them): no index fetched
RUN apk info -e musl-dev >/dev/null || apk add --no-cache musl-dev
WORKDIR /src
COPY . .
# the server's executable, cad-brand's SERVER_PROGRAM, and the image
# it goes into, which `init` writes in an install's .env
ARG PROGRAM
ARG IMAGE=""
ENV PDM_IMAGE=$IMAGE \
    CARGO_PROFILE_RELEASE_DEBUG=0 \
    CARGO_PROFILE_RELEASE_STRIP=symbols
# offline: the crates are vendored in the context (server-image.sh)
RUN --mount=type=cache,target=/src/target \
    cargo build --release --offline --locked -p pdm-server --bin "$PROGRAM" \
 && mkdir -p /out/usr/local/bin \
 && cp "target/release/$PROGRAM" "/out/usr/local/bin/$PROGRAM" \
 && ln -s "$PROGRAM" /out/usr/local/bin/server \
 && cp NOTICES.txt /out/NOTICES.txt

FROM scratch
# the registry links the image to its source by these
ARG VERSION=""
ARG SOURCE=""
LABEL org.opencontainers.image.source=$SOURCE \
      org.opencontainers.image.version=$VERSION \
      org.opencontainers.image.licenses="AGPL-3.0-or-later"
# on the default PATH by its name, so `docker compose exec server <program>
# setup` finds it; `server` a link to it, for the entry point, which takes
# no ARG; /NOTICES.txt, the open-source software in it and its licences
COPY --from=build /out/ /
USER 65532:65532
EXPOSE 7341
ENTRYPOINT ["/usr/local/bin/server"]
