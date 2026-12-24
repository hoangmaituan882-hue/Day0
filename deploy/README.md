# day0-server 自托管部署指南

`day0-server` 是零额外框架依赖的轻量级备份与 `.ics` 订阅服务，用于接收、校验并按 GFS 策略保存 Day0 的 `.day0backup` 快照，同时提供只读 iCalendar 订阅链接。

## 1. Docker Compose 快速启动

```bash
cd day0/deploy
docker compose up -d --build
docker compose logs -f day0-server
```

- 默认仅绑定 `127.0.0.1:8780`，建议通过反向代理提供 HTTPS。
- 数据持久化在 `./day0-data`（容器内 `/data`）：
  - `revisions/rev-XXXXXX.day0backup`：不可变历史快照
  - `index.json`：版本索引与当前 `head_rev`
  - `server.secrets.json`：未通过环境变量指定时自动生成的访问令牌与 ICS 令牌
- 如需显式固定令牌，取消 `docker-compose.yml` 中 `DAY0_TOKEN` / `DAY0_ICS_TOKEN` 注释，或使用 `.env` 文件注入。

## 2. 单二进制直接运行

```bash
cd day0
cargo build --release -p day0-server
./target/release/day0-server \
  --host 127.0.0.1 \
  --port 8780 \
  --data-dir ./day0-server-data
```

所有 CLI 参数均支持对应环境变量（CLI 优先于环境变量）：

| 参数 | 环境变量 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `--host` | `DAY0_HOST` | `0.0.0.0` | 监听地址 |
| `--port` | `DAY0_PORT` | `8780` | 监听端口 |
| `--data-dir` | `DAY0_DATA_DIR` | `./day0-server-data` | 数据目录 |
| `--token` | `DAY0_TOKEN` | 自动生成并持久化 | Bearer 访问令牌 |
| `--ics-token` | `DAY0_ICS_TOKEN` | 自动生成并持久化 | 只读 `.ics` 订阅令牌 |
| `--web-dir` | `DAY0_WEB_DIR` | 未启用 | 可选静态网页目录 |

未设置 `--web-dir` 时，`GET /` 返回服务元数据 JSON；若设置了 `--web-dir` 且目录存在，则安全托管其中的静态文件（带规范化路径穿越防护）。

## 3. HTTPS 反向代理

### Caddy（自动 HTTPS）

`Caddyfile`：

```caddy
day0.example.com {
    reverse_proxy 127.0.0.1:8780
}
```

若使用 `docker-compose.yml` 中的 Caddy 服务，将上游改为 `day0-server:8780`。

### Nginx

```nginx
server {
    listen 443 ssl http2;
    server_name day0.example.com;

    ssl_certificate     /etc/letsencrypt/live/day0.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/day0.example.com/privkey.pem;

    client_max_body_size 25m;

    location / {
        proxy_pass http://127.0.0.1:8780;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

### Cloudflare Tunnel

```bash
cloudflared tunnel --url http://127.0.0.1:8780
```

或在 Tunnel 配置中将 `day0.example.com` 指向 `http://127.0.0.1:8780`。

## 4. API 参考

除 `/api/health` 与 `/` 外，`/api/backups*` 接口均需请求头：

```text
Authorization: Bearer <DAY0_TOKEN>
```

| 方法与路径 | 鉴权 | 说明 |
| --- | --- | --- |
| `GET /` | 无 | 服务元数据 JSON（或静态 `index.html`） |
| `GET /api/health` | 无 | 健康检查与当前 `head_rev` / 版本数 |
| `POST /api/backups` | Bearer | 上传并校验 `.day0backup`（最大 20 MB），成功返回 `201` 与新 `rev` |
| `GET /api/backups` | Bearer | 列出所有历史版本元信息（按 `rev` 降序） |
| `GET /api/backups/latest` | Bearer | 获取当前 `head_rev` 原始 `.day0backup` JSON |
| `GET /api/backups/{rev}` | Bearer | 获取指定版本原始 `.day0backup` JSON |
| `POST /api/backups/{rev}/promote` | Bearer | 将指定历史版本提升为当前 `head_rev` |
| `GET /api/ics/{ics_token}/day0.ics` | 路径令牌 | 导出当前 `head_rev` 日程为 RFC 5545 `.ics` 订阅流 |

安全策略：恒定时间令牌比较；同一 IP 在 5 分钟内鉴权失败达到 10 次后返回 `429 Too Many Requests`（`Retry-After: 300`）；所有响应附带 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY` 与 `Cache-Control: no-store`。

## 5. `.ics` 日历订阅

首次启动日志会打印生成的订阅路径（或从 `server.secrets.json` 读取 `ics_token`）：

```text
https://day0.example.com/api/ics/<ICS_TOKEN>/day0.ics
```

在 Apple 日历 / Google 日历 / Outlook 中选择“通过 URL 添加订阅日历”并填入上述地址即可只读同步当前 `head_rev` 中的所有日程。执行 `POST /api/backups/{rev}/promote` 回滚版本后，订阅内容会随之切换。
