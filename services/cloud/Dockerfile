# The FlowShip cloud service, for an always-on host with a disk.
#   cp brand.json services/cloud/brand.json     # the Premium model ids (src/models.mjs)
#   docker build -t flowship-cloud services/cloud
#   docker run -p 8787:8787 -v flowship-data:/data --env-file <the host's settings> flowship-cloud
# Node is the version in .node-version (NODE_VERSION below must match it; a
# test checks). No build step and no packages: the service is plain Node.
# It runs as the image's non-root user `node`. The database lives in /data,
# a mounted folder that survives a new image. Run exactly one instance on it.
ARG NODE_VERSION=26.13.1
FROM node:${NODE_VERSION}-slim

ENV NODE_ENV=production \
    HOST=0.0.0.0 \
    PORT=8787 \
    DATABASE_PATH=/data/cloud.sqlite

WORKDIR /app
COPY src ./src
COPY pricing ./pricing
# The Premium names (src/models.mjs). COPY fails when the file is absent; an empty or
# incomplete copy fails here, so no image is built without the names.
COPY brand.json ./brand.json
RUN node -e "const m = JSON.parse(require('fs').readFileSync('brand.json', 'utf8')).models; if (!m || !m.flagship || !m.clipper || !m.premiumRoute) { console.error('brand.json is missing the Premium names: copy the repository root brand.json to services/cloud/ first.'); process.exit(1); }"
COPY scripts/stripe-live-setup.mjs scripts/usage-report.mjs scripts/grant.mjs ./scripts/

RUN mkdir -p /data && chown node:node /data && chmod 0700 /data
VOLUME /data
USER node

EXPOSE 8787
# /health never calls Stripe; it answers while the service runs.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD ["node", "-e", "fetch('http://127.0.0.1:' + (process.env.PORT || 8787) + '/health').then((r) => process.exit(r.ok ? 0 : 1), () => process.exit(1))"]

CMD ["node", "src/server.mjs"]
