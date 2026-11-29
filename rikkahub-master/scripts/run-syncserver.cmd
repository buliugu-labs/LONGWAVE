@echo off
cd /d D:\dev\rikkahub\rikkahub-master
call gradlew.bat :sync-server:run --args="--port 19080 --root C:\Users\35600\AppData\Local\Temp\opencode\webdav-data --user rikka:secret" --console=plain
