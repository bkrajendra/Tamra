FROM docker.io/nginxinc/nginx-unprivileged:stable-alpine-slim
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY public /usr/share/nginx/html
# Cloudflare lets browsers keep these files for hours, so a change gives them a new address.
USER root
RUN cd /usr/share/nginx/html \
    && for file in site.css site.js analytics.js; do \
        sed -i "s|/$file\"|/$file?v=$(md5sum "$file" | cut -c1-8)\"|" index.html; \
        grep -q "/$file?v=" index.html || exit 1; \
    done
USER 101:101
EXPOSE 8080
