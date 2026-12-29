# syntax=docker/dockerfile:1
FROM node:22-bookworm
WORKDIR /app
RUN corepack enable && corepack prepare pnpm@11.13.0 --activate
COPY . .
RUN --mount=type=cache,id=pnpm-administration,target=/pnpm/store \
    pnpm install --frozen-lockfile --filter @app-zum-doc/administration... \
      --store-dir /pnpm/store \
      --fetch-retries 5 \
      --fetch-retry-mintimeout 10000 \
      --fetch-retry-maxtimeout 120000 \
      --fetch-timeout 600000 \
      --network-concurrency 8
WORKDIR /app/apps/app-zum-doc-administration
ENV PORT=3001
ENV ADMINISTRATION_HOST=0.0.0.0
ENV NEXT_PUBLIC_PORTAL_URL=http://127.0.0.1:7401
ENV PORTAL_URL=http://portal:7401
EXPOSE 3001
CMD ["pnpm", "dev"]
