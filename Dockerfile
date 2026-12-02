# ---- build stage ----
# 镜像 tag 如无 9.6.0-jdk21 可换 gradle:9.6-jdk21 / gradle:jdk21
FROM gradle:9.6.0-jdk21 AS build
WORKDIR /src
COPY settings.gradle.kts build.gradle.kts gradle.properties ./
COPY gradle ./gradle
COPY gradlew gradlew.bat ./
COPY sync-server/build.gradle.kts sync-server/
# 预热依赖缓存层（失败不致命，仅影响下一层缓存命中）
RUN gradle --no-daemon -q :sync-server:dependencies >/dev/null 2>&1 || true
COPY sync-server/src sync-server/src
RUN gradle --no-daemon :sync-server:installDist

# ---- runtime stage ----
FROM eclipse-temurin:21-jre
WORKDIR /app
COPY --from=build /src/sync-server/build/install/rikka-sync/lib ./lib
EXPOSE 19080
# 数据 + 用户哈希 + 日志都在这个卷里
VOLUME ["/data"]
ENV JAVA_OPTS="-Dfile.encoding=UTF-8"
ENTRYPOINT ["sh", "-c", "java $JAVA_OPTS -cp \"lib/*\" me.rerere.syncserver.MainKt --config /data/sync-server.json --host 0.0.0.0 --root /data/webdav-data --users-file /data/users.json"]
