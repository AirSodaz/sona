# Sona HTTP API 接口参考文档

Sona 提供了一个隐私优先的本地 HTTP API 服务，旨在用于外部无头（headless）集成或编程集成。自动化工具、批量处理脚本或辅助客户端能够通过一个安全的本地 REST API 调用完全本地化的离线语音转文字服务。

---

## 配置与服务启用

API 服务支持以下两种启动方式：

### 1. GUI 客户端工作台
在主界面打开 **工具箱 -> API 服务**（通过 **设置 -> API 服务** 进入也会引导跳转至此）并配置：
- **启用 API 服务**: 切换服务开启/关闭。
- **监听地址**: 绑定 IP（例如：`127.0.0.1` 仅限本机访问；`0.0.0.0` 绑定所有网络设备，允许局域网或公网外部访问）。
- **端口**: API 服务运行的 TCP 端口（默认：`14200`）。
- **安全密钥**: 用于保护接口的可选 Bearer 令牌。点击 **生成** 可以获得安全的随机密钥，点击 **复制** 写入剪贴板。

### 2. 命令行无头模式
独立的 `sona-cli` 也可以通过同一个 API server adapter 启动本地 HTTP 服务：

```bash
sona-cli serve --host 127.0.0.1 --port 14200 --api-key your_secure_key
```

CLI `serve` 支持使用已安装离线模型进行本地 REST 批量转写、WebSocket 实时流式转写（`/v1/streaming`），以及通过环境变量（如 `GROQ_API_KEY`、`SONA_VOLCENGINE_ASR_API_KEY` 等）配置的 Online ASR 批量转写。由于 `sona-cli` 刻意保持无状态且不接入 Online LLM，`/v1/llm/polish` 与 `/v1/llm/translate` 仅在桌面 GUI 宿主中可用。

GPU 硬件加速通过 GUI 模型设置作为服务级默认值配置。Windows 上 `auto` 会先尝试 CUDA；当前打包运行时支持 DirectML 时再尝试 DirectML，最后回退 CPU。批量和流式 API 请求不支持按请求覆盖 GPU 配置。

---

## 接口认证

当配置了 **安全密钥**（API Key）后，每个发往 API 服务的请求都必须在 `Authorization` 请求头中包含 Bearer 令牌：

```http
Authorization: Bearer your_secure_key
```

如果设置中未配置 API Key，服务将允许任意未认证的请求。

---

### 1. 获取服务器信息与可用能力 (Server Info)

获取服务器平台信息、硬件状态、已安装模型以及可用的在线 ASR 提供商。

- **URL**: `/info`
- **Method**: `GET`

#### 响应 (`200 OK`)

```json
{
  "platform": "win32",
  "gpuAvailable": true,
  "models": [
    {
      "id": "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
      "name": "SenseVoice (Int8)",
      "languages": ["en", "ja", "ko", "yue", "zh"],
      "languageMode": "auto"
    }
  ],
  "vadInstalled": true,
  "punctuationInstalled": true,
  "onlineAsrProviders": [
    {
      "id": "volcengine-doubao",
      "configured": true,
      "supportsBatch": true,
      "supportsStreaming": true
    }
  ]
}
```

响应中还包含 `gpuBackends`（CUDA/Vulkan/Metal 可用性及逐引擎能力）与 `availableModels`（已安装的本地模型及已配置且支持批量转写的云端 ASR 模型）。

---

### 2. 服务健康与统计 (Server Health)

获取服务器运行时间、活跃/排队任务数以及临时存储占用情况。

- **URL**: `/health`
- **Method**: `GET`

#### 响应 (`200 OK`)

```json
{
  "status": "ok",
  "uptime": 3600,
  "activeJobs": 1,
  "pendingJobs": 0,
  "cacheSpaceBytes": 10485760
}
```

---

### 3. 列出所有任务 (List All Jobs)

查询任务管理器中所有转录任务的当前状态。

- **URL**: `/v1/transcriptions/jobs`
- **Method**: `GET`

#### 查询参数

| 参数名 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `status` | String | 否 | - | 按任务状态筛选：`pending`、`processing`、`completed`、`failed`（不区分大小写）。 |
| `limit` | Integer | 否 | - | 返回的最大任务数量。 |
| `offset` | Integer | 否 | `0` | 跳过的任务数量（分页偏移量）。 |
| `full` | Boolean | 否 | `false` | 设为 `false` 时，已完成任务的句段数组返回空列表 `[]` 以节省带宽；设为 `true` 时返回包含全部句段的完整数据。 |

#### 响应 (`200 OK`)

按任务创建时间先后顺序，返回 `job_id` 到其当前 `JobStatus` 的有序映射。
```json
{
  "c86e0c65-2746-4e56-9141-866d51bbca43": "Pending",
  "a1b2c3d4-e5f6-4g7h-8i9j-k0l1m2n3o4p5": "Processing"
}
```

---

### 4. 提交转录任务 (Submit Transcription Job)

提交本地音频/视频文件或远程网络流 URL（HTTP/HTTPS/RTMP/RTSP/m3u8）进行高性能语音识别。转录工作流会被推入队列并由后台进程排队执行。

- **URL**: `/v1/transcriptions`
- **Method**: `POST`
- **Content-Type**: `multipart/form-data` 或 `application/json`

#### 方式 A：Multipart 表单 (`multipart/form-data`)

适用于直接上传本地媒体文件，或通过表单字段传递远程网络流 URL。

| 参数名称 | 类型 | 是否必填 | 参数说明 |
| :--- | :--- | :--- | :--- |
| `file` | 二进制 | 可选* | 要转录的音频或视频文件。*`file` 与 `url` 必须且只能提供其中之一。 |
| `url` | 字符串 | 可选* | 要转录的远程网络流 URL（HTTP/HTTPS/RTMP/RTSP/m3u8）。*`file` 与 `url` 必须且只能提供其中之一。 |
| `model_id` | 字符串 | **是** | 本地已安装的 ASR 模型 ID（例如 `sensevoice`） 或已配置的云端 ASR 引擎 ID（例如 `volcengine-doubao`）。 |
| `language` | 字符串 | 否 | 目标识别语言（ISO 639-1 代码，例如：`zh`、`en`、`ja`），默认 `"auto"` 自动检测。仅目标模型实际支持的语言代码会生效，不支持的取值会被回退为 `"auto"`。各模型支持的语言清单可通过 `GET /info`（`onlineAsrProviders[].languages` / `languageMode`）与模型目录获取。 |
| `hotwords` | 字符串 | 否 | 自定义热词词汇表，用于提高特定术语识别率。每行一个热词。 |
| `webhook_url` | 字符串 | 否 | 当转录任务成功结束或失败时，用于接收结果 POST 推送的 URL。 |
| `webhook_secret` | 字符串 | 否 | 用于对 Webhook 推送报文进行 HMAC-SHA256 签名的密钥。 |

#### 方式 B：JSON 请求体 (`application/json`)

适用于转录远程网络音视频流，无需构建复杂表单。

| 参数名称 | 类型 | 是否必填 | 参数说明 |
| :--- | :--- | :--- | :--- |
| `url` | 字符串 | **是** | 远程网络流 URL（HTTP/HTTPS/RTMP/RTSP/m3u8）。 |
| `model_id` | 字符串 | **是** | 本地 ASR 模型 ID 或已配置的云端 ASR 引擎 ID。 |
| `language` | 字符串 | 否 | 目标识别语言代码（默认 `"auto"`）。 |
| `hotwords` | 字符串 | 否 | 自定义热词词汇表。 |
| `webhook_url` | 字符串 | 否 | 任务完成/失败时接收通知的 Webhook 地址。 |
| `webhook_secret` | 字符串 | 否 | 用于 Webhook 签名验证的密钥。 |

#### 返回数据 (`200 OK`)

返回包含为此转录任务分配的唯一 `job_id` 的 JSON 对象：

```json
{
  "job_id": "c86e0c65-2746-4e56-9141-866d51bbca43"
}
```

#### Curl 请求示例

**文件上传 (Multipart):**
```bash
curl -X POST http://127.0.0.1:14200/v1/transcriptions \
  -H "Authorization: Bearer your_secure_key" \
  -F "file=@/path/to/interview.wav" \
  -F "model_id=sensevoice" \
  -F "language=zh"
```

**网络流 URL (JSON):**
```bash
curl -X POST http://127.0.0.1:14200/v1/transcriptions \
  -H "Authorization: Bearer your_secure_key" \
  -H "Content-Type: application/json" \
  -d '{
    "url": "https://example.com/live/stream.m3u8",
    "model_id": "sensevoice",
    "language": "zh"
  }'
```
---

### 5. 查询任务状态 (Query Job Status)

查询转录任务的当前生命周期状态以及转录文本结果。

- **URL**: `/v1/transcriptions/:job_id`
- **Method**: `GET`

#### 状态返回数据结构

接口会根据任务的处理进度，返回以下 JSON 格式之一：

##### A. 排队中 (Pending)
任务目前在队列中排队，正等待空闲 worker 执行。
```json
"Pending"
```

##### B. 处理中 (Processing)
任务目前正在由识别引擎运行转录中。
```json
"Processing"
```

##### C. 成功完成 (Completed)
语音识别成功。返回包含秒级时间戳的分段转录文本列表：
```json
{
  "Completed": [
    {
      "id": "seg-0",
      "text": "你好，欢迎使用 Sona。",
      "start": 0.12,
      "end": 2.84,
      "isFinal": true,
      "speaker": {
        "id": "anonymous-1",
        "label": "Speaker 0",
        "kind": "anonymous"
      }
    },
    {
      "id": "seg-1",
      "text": "我们正在您的本地机器上处理语音识别。",
      "start": 3.1,
      "end": 5.6,
      "isFinal": true,
      "speaker": {
        "id": "anonymous-2",
        "label": "Speaker 1",
        "kind": "anonymous"
      }
    }
  ]
}
```

##### D. 识别失败 (Failed)
转录任务由于异常中断或文件错误而失败。返回包含具体失败原因的 JSON 对象：
```json
{
  "Failed": "Failed to decode audio file: invalid format"
}
```

#### Curl 请求示例
```bash
curl http://127.0.0.1:14200/v1/transcriptions/c86e0c65-2746-4e56-9141-866d51bbca43 \
  -H "Authorization: Bearer your_secure_key"
```

---

### 6. 删除或取消任务 (Delete / Cancel Job)

取消正在排队或执行中的任务，或从服务器中删除已完成/失败的任务及关联的临时音频文件。

- **URL**: `/v1/transcriptions/:job_id`
- **Method**: `DELETE`

#### 响应 (`204 No Content`)

任务和临时音频文件被立即清理，若任务正在执行将被立即中断。

#### Curl 请求示例
```bash
curl -X DELETE http://127.0.0.1:14200/v1/transcriptions/c86e0c65-2746-4e56-9141-866d51bbca43 \
  -H "Authorization: Bearer your_secure_key"
```

---

### 7. 获取任务音频 (Retrieve Job Audio)

流式播放或下载与任务关联的原始音频文件。支持 HTTP Range 请求，可直接嵌入 HTML5 播放器拖动播放。

- **URL**: `/v1/transcriptions/:job_id/audio`
- **Method**: `GET`

#### 查询参数

| 参数名 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `token` | String | 否 | 用于 HTML5 `<audio>` 播放器跨标签传递鉴权 token。 |

#### 响应 (`200 OK` 或 `206 Partial Content`)

返回带对应 `Content-Type` 的音频二进制流。

---

### 8. 导出字幕与文本 (Export Job Subtitles)

将已完成转写的任务结果导出为标准字幕或文本格式。

- **URL**: `/v1/transcriptions/:job_id/export`
- **Method**: `GET`

#### 查询参数

| 参数名 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `format` | String | 否 | `srt` | 导出格式：`srt`、`vtt`、`json`、`txt`、`md`。 |
| `mode` | String | 否 | `original` | 模式：`original`（原文）、`translation`（仅译文）、`bilingual`（双语对照）。 |

#### 响应 (`200 OK`)

响应头包含 `Content-Disposition: attachment; filename="{job_id}.{format}"`，触发浏览器原生文件下载。

---

### 9. LLM 片段文本润色 (LLM Segment Polish)

调用桌面端配置的大语言模型对转写片段进行文本润色与标点规整。

- **URL**: `/v1/llm/polish`
- **Method**: `POST`
- **Content-Type**: `application/json`

#### 请求体

```json
{
  "segments": [
    {
      "id": "seg-0",
      "start": 0.0,
      "end": 2.5,
      "text": "嗯那个你好世界",
      "isFinal": true
    }
  ]
}
```

#### 响应 (`200 OK`)

```json
{
  "segments": [
    {
      "id": "seg-0",
      "start": 0.0,
      "end": 2.5,
      "text": "你好，世界。",
      "isFinal": true
    }
  ]
}
```

---

### 10. LLM 片段文本翻译 (LLM Segment Translation)

调用配置的大语言模型对转写片段进行指定目标语言翻译。

- **URL**: `/v1/llm/translate`
- **Method**: `POST`
- **Content-Type**: `application/json`

#### 请求体

```json
{
  "segments": [
    {
      "id": "seg-0",
      "start": 0.0,
      "end": 2.5,
      "text": "你好，世界。",
      "isFinal": true
    }
  ],
  "target_language": "en"
}
```

#### 响应 (`200 OK`)

返回填充了 `translation` 字段的片段数组。

---

### 11. WebSocket 实时流式转录 (WebSocket Streaming)

基于 WebSocket 全双工长连接的实时语音识别通道。

- **URL**: `/v1/streaming` (或 `ws://127.0.0.1:14200/v1/streaming?token=your_secure_key`)
- **协议**: WebSocket

#### 握手认证
支持在 Query 中携带 `?token=...` / `?api_key=...`，或在握手请求头中传递 `Authorization: Bearer <key>`。

#### 交互流程
1. **客户端 -> 服务端 (文本 JSON)** 发送启动配置：
   ```json
   {
     "type": "start",
     "model_id": "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
     "language": "auto",
     "hotwords": null,
     "vad_model_id": "silero-vad"
   }
   ```
2. **服务端 -> 客户端 (文本 JSON)** 确认启动：
   ```json
   {
     "type": "started",
     "session_id": "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d"
   }
   ```
3. **客户端 -> 服务端 (二进制)**：
   持续发送 16kHz、16位小端单声道 PCM 数据块（`pcm_s16le`）。
4. **服务端 -> 客户端 (文本 JSON)**：
   实时推送阶段性与终态识别结果片段：
   ```json
   {
     "type": "segment",
     "segment": {
       "id": "...",
       "text": "你好世界",
       "start": 0.0,
       "end": 1.8,
       "isFinal": false
     }
   }
   ```
5. **客户端 -> 服务端 (文本 JSON)** 发送停止并断开：
   `{"type": "stop"}`
---

## Webhooks 结果推送与安全校验

如果在提交任务时指定了 `webhook_url`，Sona 会在任务最终处于成功（Completed）或失败（Failed）状态时，向该 URL 发送包含最终 JSON 数据结构的 POST 请求。

### Webhook 签名计算 (`X-Sona-Signature`)

为了防止未经授权的冒充推送，可以在提交任务时提供一个 `webhook_secret`。Sona 将使用该密钥对 POST 请求的整个 body 字符串计算 HMAC-SHA256 签名，并通过请求头传递：

- **请求头名称**: `X-Sona-Signature`
- **数据结构**: `sha256=<hex_encoded_signature>`

#### 接收端校验算法示例 (Node.js)
```javascript
const crypto = require('crypto');

function verifySignature(payloadString, secret, receivedSignatureHeader) {
  const [algorithm, signature] = receivedSignatureHeader.split('=');
  if (algorithm !== 'sha256') return false;

  const expectedSignature = crypto
    .createHmac('sha256', secret)
    .update(payloadString)
    .digest('hex');

  return crypto.timingSafeEqual(
    Buffer.from(signature, 'hex'),
    Buffer.from(expectedSignature, 'hex')
  );
}
```
