# The PHP oracle for php2rs_compatibility_tools::intl: PHP 8.4.27 with ext-intl
# built against ICU 78.3, the ICU release symfony/intl v8.1.5's data comes
# from (Resources/data/version.txt, git-info.txt: release-78.3, 21d1eb0f).
# The Rust side collates with ICU4X on the same CLDR (48), so the recorded
# answers and the port use the same locale data. The other recorders keep
# the bookworm image (ICU 72.1, Dockerfile). Recording and comparison
# only; never deployed.
FROM php:8.4.27-cli-bookworm

ARG ICU_VERSION=78.3
ARG ICU_MD5=a7b736b570ef0e180c96a31715a00c78

RUN apt-get update \
    && apt-get install -y --no-install-recommends curl g++ make pkg-config \
    && rm -rf /var/lib/apt/lists/* \
    && cd /tmp \
    && curl -fsSL -o icu.tgz "https://github.com/unicode-org/icu/releases/download/release-${ICU_VERSION}/icu4c-${ICU_VERSION}-sources.tgz" \
    && echo "${ICU_MD5}  icu.tgz" | md5sum -c - \
    && tar xzf icu.tgz \
    && cd icu/source \
    && ./runConfigureICU Linux --prefix=/opt/icu --disable-tests --disable-samples \
    && make -j"$(nproc)" \
    && make install \
    && cd / && rm -rf /tmp/icu /tmp/icu.tgz

ENV PKG_CONFIG_PATH=/opt/icu/lib/pkgconfig
ENV LD_LIBRARY_PATH=/opt/icu/lib

RUN docker-php-ext-configure intl \
    && docker-php-ext-install intl \
    && php -r 'if (INTL_ICU_VERSION !== getenv("ICU_VERSION")) { fwrite(STDERR, "ICU ".INTL_ICU_VERSION."\n"); exit(1); }'

# /work is this repository (read-only).
WORKDIR /work
ENTRYPOINT ["php", "-d", "display_errors=stderr"]
