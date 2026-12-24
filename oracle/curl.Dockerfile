# The PHP oracle for php2rs_compatibility_tools::curl: PHP 8.4.27 whose curl extension is built
# against the libcurl that the crate curl-sys bundles (8.22.0), with the
# protocols and features that its build.rs chooses. php:8.4.27-cli-bookworm
# itself has Debian's libcurl 7.88.1, whose options, error texts and getinfo
# keys differ. CURL_SYS is the version in Cargo.lock; raise both together.
# Recording and comparison only; never deployed.
FROM php:8.4.27-cli-bookworm

ARG CURL_SYS=0.4.91+curl-8.22.0
ARG CURL_SYS_SHA256=cd39579123e45bf762716bb893d43886ed1cabe6289455be29a4f1d4e37afb06

# The crate leaves out libcurl's documentation, which its CMakeLists.txt adds.
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake libnghttp2-dev libonig-dev libssl-dev zlib1g-dev \
    && rm -rf /var/lib/apt/lists/* \
    && cd /tmp \
    && curl -fsSL -o curl-sys.tgz "https://static.crates.io/crates/curl-sys/curl-sys-${CURL_SYS}.crate" \
    && echo "${CURL_SYS_SHA256}  curl-sys.tgz" | sha256sum -c - \
    && tar xzf curl-sys.tgz \
    && cd "curl-sys-${CURL_SYS}/curl" \
    && mkdir -p docs/examples \
    && touch docs/CMakeLists.txt docs/examples/CMakeLists.txt \
    && cmake -B build -DCMAKE_INSTALL_PREFIX=/opt/curl -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_BUILD_TYPE=Release \
        -DBUILD_CURL_EXE=OFF -DBUILD_TESTING=OFF -DBUILD_LIBCURL_DOCS=OFF -DBUILD_MISC_DOCS=OFF -DENABLE_CURL_MANUAL=OFF \
        -DCURL_USE_OPENSSL=ON -DUSE_NGHTTP2=ON -DCURL_ENABLE_NTLM=ON -DCURL_BROTLI=OFF -DCURL_ZSTD=OFF \
        -DCURL_USE_LIBPSL=OFF -DCURL_USE_LIBSSH2=OFF -DUSE_LIBIDN2=OFF \
        -DCURL_DISABLE_DICT=ON -DCURL_DISABLE_FTP=ON -DCURL_DISABLE_GOPHER=ON -DCURL_DISABLE_IMAP=ON \
        -DCURL_DISABLE_LDAP=ON -DCURL_DISABLE_LDAPS=ON -DCURL_DISABLE_POP3=ON -DCURL_DISABLE_RTSP=ON \
        -DCURL_DISABLE_SMB=ON -DCURL_DISABLE_SMTP=ON -DCURL_DISABLE_TELNET=ON -DCURL_DISABLE_TFTP=ON \
    && cmake --build build -j"$(nproc)" \
    && cmake --install build \
    && cd / && rm -rf /tmp/curl-sys*

# The image's PHP has curl built in, so this is a second PHP beside it.
RUN docker-php-source extract \
    && cd /usr/src/php \
    && PKG_CONFIG_PATH=/opt/curl/lib/pkgconfig LDFLAGS=-Wl,-rpath,/opt/curl/lib \
        ./configure --prefix=/opt/php --disable-all --disable-cgi --disable-phpdbg \
        --with-curl --with-openssl --enable-mbstring --enable-filter --enable-pcntl --enable-posix \
    && make -j"$(nproc)" \
    && make install \
    && docker-php-source delete \
    && /opt/php/bin/php -r 'if (curl_version()["version_number"] !== 0x081600) { fwrite(STDERR, "libcurl ".curl_version()["version"]."\n"); exit(1); }'

# /work is this repository (read-only).
WORKDIR /work
ENTRYPOINT ["/opt/php/bin/php", "-d", "display_errors=stderr"]
