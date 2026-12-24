# syntax=docker/dockerfile:1
# Admin SPA 构建阶段：产物编入 aries-server Binary（include_dir），
# 运行时由 Axum 在 /admin/ 下从内存直出，无需单独域名/静态目录
FROM node:24-bookworm-slim AS admin-builder
# 国内构建加速（可选）：docker build --build-arg USE_CN_MIRROR=1 ...
# 切换 corepack 下载源与 npm registry 到 npmmirror；不传或为空则保持官方源，构建行为不变
ARG USE_CN_MIRROR=""
RUN if [ -n "$USE_CN_MIRROR" ]; then \
      npm config set registry https://registry.npmmirror.com; \
      export COREPACK_NPM_REGISTRY=https://registry.npmmirror.com; \
    fi \
 && corepack enable && corepack prepare pnpm@11.9.0 --activate
WORKDIR /build
# 先只拷贝 Workspace 清单与各包 package.json，利用层缓存隔离业务代码改动与依赖安装
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/admin/package.json ./apps/admin/
COPY apps/web/package.json ./apps/web/
COPY packages/api-client/package.json ./packages/api-client/
COPY packages/design-tokens/package.json ./packages/design-tokens/
# 与 web.Dockerfile 共享 BuildKit pnpm store 缓存；仅安装 @aries/admin 及其 Workspace 依赖
RUN --mount=type=cache,id=pnpm-store,target=/pnpm/store \
    pnpm install --frozen-lockfile --filter @aries/admin... --store-dir=/pnpm/store
# 仅拷贝构建 Admin 所需目录，避免 backend/ 或 apps/web/ 改动使本阶段缓存失效
COPY packages ./packages
COPY apps/admin ./apps/admin
# base=/admin/：产物由服务端挂在 /admin/ 下，资源引用必须带该前缀
RUN pnpm --filter @aries/admin build:embedded

# 构建整个 Workspace 后仅保留 aries-server Binary
FROM rust:bookworm AS builder
ARG TARGETARCH
# 国内构建加速（可选）：docker build --build-arg USE_CN_MIRROR=1 ...
# 默认使用 rsproxy（与本地同步一致，避免阿里云镜像同步滞后找不到当天发布的新版本 crate）；
# 若 rsproxy 偶发 504，可通过 --build-arg CARGO_REGISTRY_MIRROR=sparse+https://mirrors.sjtug.sjtu.edu.cn/crates.io-index/ 切换。
# 不传或为空 USE_CN_MIRROR 时保持官方源。
ARG USE_CN_MIRROR=""
ARG CARGO_REGISTRY_MIRROR="sparse+https://rsproxy.cn/index/"
RUN if [ -n "$USE_CN_MIRROR" ]; then \
      printf '[source.crates-io]\nreplace-with = "cn-mirror"\n[source.cn-mirror]\nregistry = "%s"\n' "$CARGO_REGISTRY_MIRROR" > "$CARGO_HOME/config.toml"; \
    fi
WORKDIR /build
# 仅拷贝 Rust Workspace 与 Migration，避免 apps/web/ 等改动触发 Rust 重建
COPY Cargo.toml Cargo.lock ./
COPY backend ./backend
COPY migrations ./migrations
# Admin SPA 产物（来自 admin-builder 阶段）编入 binary：include_dir 在编译期读取该目录，
# 必须位于 cargo build 之前；本地构建则直接复用仓库里已构建的 apps/admin/dist
COPY --from=admin-builder /build/apps/admin/dist ./apps/admin/dist
# rust:bookworm 镜像预装 latest stable 工具链，直接用于构建（仓库不再带 rust-toolchain.toml：
# channel=stable 会被 rustup 当成工具链别名再下载一遍，国内构建会卡在 Downloading components）。
# 挂载 Cargo registry/git 与 target 缓存（不进最终镜像），并将产物拷出缓存挂载目录供下阶段 COPY。
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=cargo-target-${TARGETARCH:-amd64},target=/build/target,sharing=locked \
    cargo build --release -p aries-server \
 && mkdir -p /build/out \
 && cp /build/target/release/aries-server /build/out/aries-server

FROM debian:bookworm-slim
# 与 builder 相同开关：切换 Debian 软件源镜像（仅影响 ca-certificates 安装）
ARG USE_CN_MIRROR=""
RUN if [ -n "$USE_CN_MIRROR" ]; then \
      sed -i 's|deb.debian.org|mirrors.ustc.edu.cn|g' /etc/apt/sources.list /etc/apt/sources.list.d/debian.sources 2>/dev/null || true; \
    fi \
 && apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates gosu \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --create-home aries \
 && mkdir -p /var/lib/aries/media /var/lib/aries/logs \
 && chown -R aries:aries /var/lib/aries
COPY --from=builder /build/out/aries-server /usr/local/bin/aries-server
COPY deploy/docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
RUN chmod +x /usr/local/bin/docker-entrypoint.sh
# 独立运行（非 Compose）时的合理默认：对应上面预建并 chown 过的子目录；
# Compose 的 environment: 同名变量优先，覆盖行为不变
ENV MEDIA_LOCAL_DIR=/var/lib/aries/media \
    LOG_DIR=/var/lib/aries/logs
WORKDIR /var/lib/aries
# 以 root 启动 entrypoint：修复数据目录属主后降权到 aries 运行（postgres 官方镜像同款模式），
# bind mount / named volume 场景下都不再需要手工处理属主
ENTRYPOINT ["docker-entrypoint.sh"]
EXPOSE 8088
CMD ["aries-server"]
# 仓库根目录执行；首次编译 10–40 分钟，建议加 --progress=plain 看输出
# docker build -f deploy/server.Dockerfile --progress=plain --build-arg USE_CN_MIRROR=1 -t aries-server:0.0.1 .
# docker tag aries-server:0.0.2 registry.cn-hangzhou.aliyuncs.com/zhaoyangkun/aries-server:latest
# docker push registry.cn-hangzhou.aliyuncs.com/zhaoyangkun/aries-server:latest