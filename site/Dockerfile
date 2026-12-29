FROM docker.io/nginxinc/nginx-unprivileged:stable-alpine-slim
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY public /usr/share/nginx/html
USER 101:101
EXPOSE 8080
