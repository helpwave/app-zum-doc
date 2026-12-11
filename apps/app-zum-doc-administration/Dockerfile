FROM node:22-bookworm
WORKDIR /app
RUN corepack enable && corepack prepare pnpm@11.13.0 --activate
COPY . .
RUN pnpm install --frozen-lockfile --filter @app-zum-doc/administration...
WORKDIR /app/apps/app-zum-doc-administration
ENV PORT=3001
ENV ADMINISTRATION_HOST=0.0.0.0
ENV NEXT_PUBLIC_PORTAL_URL=http://127.0.0.1:7401
ENV PORTAL_URL=http://portal:7401
EXPOSE 3001
CMD ["pnpm", "dev"]
