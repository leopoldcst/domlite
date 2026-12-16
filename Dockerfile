# domlite as an MCP server over stdio, with Chromium included.
#   docker build -t domlite .
#   docker run -i --rm domlite            # MCP on stdin/stdout
#   claude mcp add domlite -- docker run -i --rm domlite

FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends chromium ca-certificates fonts-liberation \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --create-home --uid 1000 domlite
COPY --from=build /src/target/release/domlite /usr/local/bin/domlite
USER domlite
# Chromium's sandbox needs privileges a container doesn't have by default;
# the container itself is the isolation boundary.
ENV DOMLITE_CHROME=/usr/bin/chromium \
    DOMLITE_NO_SANDBOX=1
ENTRYPOINT ["domlite"]
CMD ["mcp"]
