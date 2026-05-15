ARG LLVM_VERSION=20
ARG RUST_TOOLCHAIN=nightly-2026-04-15

FROM ubuntu:24.04 AS builder
ARG LLVM_VERSION
ARG RUST_TOOLCHAIN
ENV DEBIAN_FRONTEND=noninteractive \
    CARGO_HOME=/usr/local/cargo \
    RUSTUP_HOME=/usr/local/rustup

RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl gnupg lsb-release wget xz-utils \
    && curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key \
         | gpg --dearmor -o /usr/share/keyrings/llvm.gpg \
    && echo "deb [signed-by=/usr/share/keyrings/llvm.gpg] http://apt.llvm.org/noble/ llvm-toolchain-noble-${LLVM_VERSION} main" \
         > /etc/apt/sources.list.d/llvm.list \
    && apt-get update && apt-get install -y --no-install-recommends \
        clang-${LLVM_VERSION} lld-${LLVM_VERSION} llvm-${LLVM_VERSION} \
        libclang-${LLVM_VERSION}-dev

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --default-toolchain none --profile minimal \
    && /usr/local/cargo/bin/rustup toolchain install ${RUST_TOOLCHAIN} \
         --component rust-src --component clippy --component rustfmt \
         --target aarch64-unknown-none-softfloat \
    && /usr/local/cargo/bin/rustup default ${RUST_TOOLCHAIN} \
    && chmod -R a+rwX ${CARGO_HOME} ${RUSTUP_HOME}

FROM ubuntu:24.04 AS runtime
ARG LLVM_VERSION
ARG USER_UID=1000
ARG USER_GID=1000

ENV DEBIAN_FRONTEND=noninteractive \
    PATH=/usr/local/cargo/bin:/usr/lib/llvm-${LLVM_VERSION}/bin:$PATH \
    CARGO_HOME=/usr/local/cargo \
    RUSTUP_HOME=/usr/local/rustup \
    LIBCLANG_PATH=/usr/lib/llvm-${LLVM_VERSION}/lib \
    CLANG_PATH=/usr/lib/llvm-${LLVM_VERSION}/bin/clang

# libclang-cpp.so / libLLVM.so / libclang.so live in the multiarch dir, not
# under /usr/lib/llvm-${LLVM_VERSION}, so re-add the LLVM repo here.
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl gnupg \
    && curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key \
         | gpg --dearmor -o /usr/share/keyrings/llvm.gpg \
    && echo "deb [signed-by=/usr/share/keyrings/llvm.gpg] http://apt.llvm.org/noble/ llvm-toolchain-noble-${LLVM_VERSION} main" \
         > /etc/apt/sources.list.d/llvm.list \
    && apt-get update && apt-get install -y --no-install-recommends \
        libclang-cpp${LLVM_VERSION} libllvm${LLVM_VERSION} libclang1-${LLVM_VERSION} \
        gcc libc6-dev \
        git python3 device-tree-compiler \
    && apt-get purge -y --auto-remove curl gnupg \
    && apt-get clean \
    && rm -rf /var/lib/apt/lists/* /var/cache/apt/archives/* /tmp/* /var/tmp/*

COPY --from=builder /usr/lib/llvm-${LLVM_VERSION} /usr/lib/llvm-${LLVM_VERSION}
COPY --from=builder /usr/local/cargo              /usr/local/cargo
COPY --from=builder /usr/local/rustup             /usr/local/rustup

RUN ln -sf /usr/lib/llvm-${LLVM_VERSION}/bin/clang        /usr/local/bin/clang \
    && ln -sf /usr/lib/llvm-${LLVM_VERSION}/bin/ld.lld       /usr/local/bin/ld.lld \
    && ln -sf /usr/lib/llvm-${LLVM_VERSION}/bin/llvm-ar      /usr/local/bin/llvm-ar \
    && ln -sf /usr/lib/llvm-${LLVM_VERSION}/bin/llvm-objcopy /usr/local/bin/llvm-objcopy

RUN chown -R ${USER_UID}:${USER_GID} /usr/local/cargo /usr/local/rustup

RUN clang --version >/dev/null \
    && ld.lld --version >/dev/null \
    && llvm-objcopy --version >/dev/null \
    && rustc --version >/dev/null \
    && cargo --version >/dev/null

# Ubuntu 24.04 ships a default `ubuntu` user at UID/GID 1000.
RUN userdel -r ubuntu 2>/dev/null || true \
    && groupadd -g ${USER_GID} builder \
    && useradd -m -u ${USER_UID} -g ${USER_GID} -s /bin/bash builder
USER builder
WORKDIR /work

CMD ["cargo", "xtask", "build", "--release"]
