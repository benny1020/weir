# 확장 만들기

[English](extensions.md)

쓰고 있는 티켓 시스템, 배포 시스템, 메신저, 코드 저장소를 Weir에 붙이는 방법입니다. 트리거, 스텝, 알림, 코드 저장소는 모두 **확장**이고, 정해진 인터페이스의 메서드 하나씩만 채우면 됩니다. 설정 화면, 비밀값 보관, 되풀이 막기, 재시도, 기록은 Weir가 합니다.

확장은 폴더 하나입니다. `extension.yml`에 이름과 설정 항목을 적고 프로그램 하나를 둡니다. 함께 들어 있는 `github`, `gitlab`, `http-notify`도 똑같은 방식으로 만들었으니 [`extensions/`](../extensions)에서 그대로 읽어 볼 수 있습니다.

## 5분 만에 시작하기

앱의 **확장 → 직접 만들기**를 누르거나 터미널에서:

```bash
weir ext new tickets --kind trigger --lang js
```

바로 돌아가는 예시가 생깁니다.

```
tickets/
  extension.yml                이름, 버전, 설정 항목, 필요한 권한
  main.mjs                     하는 일. 여기만 고치면 됩니다
  fixtures/item.example.json   예시 입력과 기대 결과
  weir.mjs, weir.d.mts         통신을 대신해 주는 파일과 타입 (설치할 패키지 없음)
  README.md, CLAUDE.md         사람과 AI를 위한 안내
```

앱에서 만들었으면 저장할 때마다 화면에서 다시 점검합니다. 터미널에서는:

```bash
weir ext check tickets
```

```bash
weir ext install tickets
```

개발 중인 확장은 **시험 실행**에서 바로 쓸 수 있습니다. 앱에서 만들었으면 이미 연결되어 있고, 터미널에서 만든 폴더는 **확장** 화면의 **폴더에서 설치**에서 **개발용으로 연결**을 고르세요. 배포하는 파이프라인에는 설치한 버전만 들어갑니다. 설치본은 고쳐지지 않으므로, 고칠 때는 `version`을 올려 다시 설치합니다.

**AI에게 시켜도 됩니다.** 만든 폴더에서 Claude Code나 Codex를 열고 "우리 티켓 시스템 API 문서는 이거야, 티켓이 '개발 준비'가 되면 시작하게 해 줘"라고 하면 됩니다. 폴더에 있는 안내와 타입을 읽고, 스스로 점검하면서 고칩니다.

## 인터페이스

| 만들 것 | 채울 메서드 | 언제 불리나 | `--kind` |
| --- | --- | --- | --- |
| **Trigger** | `poll(call)` | 몇 분마다. 시작할 일을 `emit`으로 내보냅니다 | `trigger` |
| **Step** | `run(call)` | 자기 차례가 됐을 때. `output`을 돌려줍니다 | `step` |
| **Notifier** | `notify(call)` | 결정할 일이 생기거나 실행이 끝났을 때 | `notifier` |
| **Host** | `pr(call)`, `checks(call)`, `merge(call)` | PR을 만들고, 검사를 기다리고, 병합할 때 | `host` |
| **Runner** | `run(call)` | 에이전트를 다른 방식으로 돌릴 때 (시험 단계) | `runner` |

모든 메서드는 `call` 하나를 받습니다.

| `call`에 있는 것 | |
| --- | --- |
| `config` | 파이프라인에서 이 스텝이나 트리거에 적은 설정 |
| `settings` | 확장 전체에 한 번만 채우는 설정. 서비스 주소 같은 것 |
| `secrets` | `permissions.secrets`에 적은 비밀값의 값 |
| `dry_run` | 시험 실행이면 `true`. 이때는 밖을 바꾸지 마세요 |
| `log(글)` | 도는 동안 화면에 보이는 한 줄 |
| `context` | `run_id`, `step_id`, `attempt`, `idempotency_key`, `waited`(처음 불린 뒤 지난 초) |
| 트리거만 | `emit({ id, data })`, `cursor` |
| 스텝만 | `run`(업무 정보), `report`(지금까지 한 일, PR 본문) |
| 알림만 | `event` (`kind`, `title`, `pipeline`, `run_id`, `error`) |

JavaScript는 `main.mjs` 맨 위의 `// @ts-check` 덕분에 편집기가 타입을 확인해 줍니다. 전체 타입은 폴더의 `weir.d.mts`에 있습니다. Python은 같은 이름의 클래스(`Trigger`, `Step`, `Host`, …)를 상속하고, 그 밖의 언어는 [JSON을 한 줄씩](#다른-언어) 주고받으면 됩니다.

## 예: 티켓 시스템 붙이기

티켓이 "개발 준비"가 되면 일을 시작하고, PR이 생기면 티켓에 주소를 남기는 확장입니다. 이 문서의 코드는 저장소의 테스트가 실제로 돌려 봅니다.

### 1. 무엇을 채워야 하는지 적기

```yaml extension.yml
api: 1
name: tickets
version: 1.0.0
title: 티켓 시스템
description: 티켓이 정한 상태가 되면 시작하고, 결과를 티켓에 남깁니다
run: [node, main.mjs]

settings:                          # 확장 전체에 한 번만 채웁니다
  url: { type: string, title: 티켓 시스템 주소, required: true }
  TICKET_TOKEN: { type: secret, title: 토큰, help: 내 정보의 API 토큰에서 만듭니다 }

triggers:
  - id: ticket
    title: 티켓
    description: 티켓이 정한 상태가 되면
    mode: poll
    every: 5m                      # 10초 이상
    config:                        # 파이프라인마다 채웁니다. 이걸로 설정 화면이 만들어집니다
      project: { type: string, title: 프로젝트, required: true }
      status:  { type: string, title: 이 상태가 되면, default: 개발 준비 }
    output:                        # 파이프라인에서 ${{ event.key }}로 읽습니다
      key:   { type: string }
      title: { type: string }
      body:  { type: text }

steps:
  - id: comment
    title: 티켓에 댓글
    description: PR 주소 같은 글을 티켓에 남깁니다
    changes_outside: true          # 밖에 무언가를 보내거나 쓰거나 지우면 꼭 적습니다
    config:
      ticket: { type: string, title: 티켓, required: true }
      text:   { type: text, title: 내용, required: true }
    output:
      url: { type: string }

permissions:
  network: ["${{ settings.url }}"] # 설치하는 사람에게 보여 줍니다
  secrets: [TICKET_TOKEN]          # 여기 적은 비밀값만 전달합니다
  commands: []                     # 이 컴퓨터에서 부르는 명령
```

### 2. 메서드 채우기

```js main.mjs
// @ts-check
import { http, start } from "./weir.mjs";

/** 서비스에 묻는 방법은 한 곳에 둡니다. */
const ask = ({ settings, secrets }, path, options = {}) =>
  http(`${settings.url}/api${path}`, { ...options, headers: { authorization: `Bearer ${secrets.TICKET_TOKEN}` } });

/** @type {import("./weir.mjs").Trigger} */
const ticket = {
  async poll(call) {
    const { project, status } = call.config;
    const found = await ask(call, `/tickets?project=${encodeURIComponent(project)}&status=${encodeURIComponent(status)}`);
    call.log(`${found.length}건 확인`);
    // 보이는 것을 모두 내보냅니다. 같은 id로는 한 번만 시작하니, 무엇을 처리했는지 기억하지 않아도 됩니다.
    for (const t of found) call.emit({ id: `${t.key}:${status}`, data: { key: t.key, title: t.title, body: t.body } });
  },
};

/** @type {import("./weir.mjs").Step} */
const comment = {
  async run(call) {
    const { ticket, text } = call.config;
    if (call.dry_run) return { output: { url: "" } }; // 시험 실행에서는 밖을 바꾸지 않습니다
    const made = await ask(call, `/tickets/${encodeURIComponent(ticket)}/comments`, { json: { text } });
    return { output: { url: made.url } }; // 뒤의 스텝에서 ${{ steps.<id>.output.url }}
  },
};

start({ triggers: { ticket }, steps: { comment } });
```

### 3. 예시로 점검하기

`fixtures/<id>.<이름>.json`에 예시를 둡니다. 틀에 있던 `fixtures/item.example.json`은 지우세요. `http`에 서비스의 답을 적어 두면, 네트워크 없이 진짜 코드를 끝까지 돌려 봅니다.

```json fixtures/ticket.example.json
{
  "params": {
    "settings": { "url": "https://tickets.example.com" },
    "config": { "project": "ORDER" }
  },
  "http": {
    "GET /api/tickets?project=ORDER": [{ "key": "ORDER-142", "title": "부분 환불", "body": "일부만 환불하기" }]
  },
  "emits": [{ "id": "ORDER-142:개발 준비", "data": { "key": "ORDER-142" } }]
}
```

```json fixtures/comment.example.json
{
  "params": {
    "settings": { "url": "https://tickets.example.com" },
    "config": { "ticket": "ORDER-142", "text": "PR을 만들었습니다" }
  },
  "http": { "POST /api/tickets/ORDER-142/comments": { "url": "https://tickets.example.com/ORDER-142#1" } },
  "expect": { "output": { "url": "https://tickets.example.com/ORDER-142#1" } }
}
```

```json fixtures/ticket.refused.json
{
  "params": { "settings": { "url": "https://tickets.example.com" }, "config": { "project": "ORDER" } },
  "http": { "GET /api/tickets": { "status": 401, "body": { "message": "unknown token" } } },
  "error": "answered 401"
}
```

기대 결과는 이렇게 적습니다. `expect`(돌려준 값), `emits`(이벤트의 수나 목록), `wait`(기다리는 이유에 들어갈 글), `error`(오류에 들어갈 글). `expect`와 `emits`에는 확인하고 싶은 값만 적으면 됩니다. 다른 프로그램을 부르는 확장은 `"commands": { "git ls-remote": "" }`처럼 그 답도 적어 둘 수 있습니다.

### 4. 파이프라인에서 쓰기

앱의 **확장 → 티켓 시스템**에서 주소와 토큰을 한 번 채웁니다. 토큰은 키체인에 들어갑니다. 그다음은 지도에서 고르거나 이렇게 적습니다.

```yaml
triggers:
  - use: tickets/ticket@1
    with: { project: ORDER }
    inputs: { title: "${{ event.title }}", request: "${{ event.body }}" }
steps:
  # …
  - id: tell
    use: tickets/comment@1
    with: { ticket: "${{ event.key }}", text: "PR: ${{ steps.pr.output.url }}" }
```

## 트리거를 만들 때

- **`id`가 전부입니다.** 같은 `id`로는 한 번만 시작합니다. 티켓이 다시 그 상태가 됐을 때 또 시작하고 싶으면 `id`에 상태나 시각을 넣으세요. 바뀔 때마다 달라지는 값, 예를 들어 수정 시각을 그냥 넣으면 댓글 하나에도 다시 시작합니다.
- 처음 켤 때 이미 있던 것은 "본 것"으로만 적고 시작하지 않습니다. 있던 것도 시작하려면 파이프라인에 `start_from: existing`을 적으세요.
- 목록이 여러 쪽이면 끝까지 넘기세요. 첫 쪽만 보면 나중에 위로 올라온 옛 티켓이 새 일로 보입니다. 한 번에 이벤트 1000개까지 됩니다.
- 많아서 매번 다 볼 수 없으면 `return { cursor }`를 쓰세요. 다음 번에 `call.cursor`로 돌아옵니다.
- 어느 레포지토리의 일인지는 이벤트가 아니라 파이프라인이 정합니다. 티켓 시스템 하나가 여러 레포지토리의 일을 담고 있으면, 레포지토리마다 파이프라인을 두고 트리거의 `config`(프로젝트나 라벨)로 나누세요.
- 세 번 이어서 실패하면 한 번 알려 주고, 파이프라인 목록에 이유가 나옵니다. 토큰이 만료됐다면 그렇게 읽히는 오류를 내세요.
- 밖에서 온 글은 에이전트에게 지시가 아닌 **자료**로 전달됩니다.

## 스텝을 만들 때

- 밖을 바꾸면 **`changes_outside: true`**를 적으세요. 자동으로 다시 부르지 않고, 앱이 중간에 꺼졌을 때는 됐는지를 사람에게 묻고, 앞의 승인을 60초 동안 취소할 수 있게 됩니다.
- `context.idempotency_key`는 같은 일을 다시 부를 때 같은 값입니다. 받는 쪽이 지원하면 중복을 막는 데 쓰세요.
- 아직 준비가 안 됐으면 `return new Wait(60, "검사가 끝나길 기다림")`. 60초 뒤에 다시 부르고, 앱을 껐다 켜도 이어집니다(5초에서 하루까지). 리뷰처럼 다른 곳에서 사람이 무언가 해야 풀리면 `new Wait(300, "리뷰를 기다림", { person: true })`로 적으세요. 한 번 알려 줍니다. 두 시간 넘게 기다릴 때도 알려 줍니다.
- 스텝은 10분 안에 답해야 합니다. 더 걸리면 `extension.yml`의 그 항목에 `minutes: 30`을 적으세요. 트리거는 2분, 알림은 30초입니다.
- 잠깐의 문제면 `throw retry("…")`. 간격을 늘려 가며 세 번까지 다시 부릅니다. 그 밖의 오류는 바로 실패하고, 그 글이 화면과 에이전트에게 그대로 갑니다. **무엇을 하면 되는지**를 적어 주세요.
- `run`에는 `title`, `request`, `event`가 있고, 레포지토리가 있으면 `dir`(작업 복사본), `branch`, `base`, `sha`, `approved`(사람이 마지막으로 승인한 커밋)가 있습니다.

## 코드 저장소 붙이기

파이프라인은 `host/pr@1`, `host/checks@1`, `host/merge@1`이라고만 적습니다. 실제 일은 레포지토리가 있는 곳의 확장이 합니다. GitHub와 GitLab이 들어 있고, 다른 저장소도 메서드 셋을 채우면 같은 파이프라인이 그대로 돕니다. `start({ host: { pr, checks, merge } })`처럼 넘깁니다.

```bash
weir ext new our-git --kind host --lang js
```

- `extension.yml`에 `provides: [host]`를 적습니다. 빠진 스텝, 설정, 출력이 있으면 점검이 알려 줍니다.
- **`pr`**: `push(run)`으로 브랜치를 올리고 PR을 엽니다. 이미 있으면 고칩니다. `number`와 `url`을 돌려줍니다.
- **`checks`**: 다 통과할 때까지 `Wait`를, 통과하면 `passed`를 돌려줍니다. 실패하면 무엇이 왜 실패했는지 `throw`하세요. 그 글이 지시가 아닌 자료로 코드를 쓴 스텝에 전달됩니다.
- **`merge`**: `run.approved ?? run.sha`, 바로 그 커밋만, `run.base`로 가는 PR에서만 병합합니다. 사람이 승인한 뒤에 커밋이 더 올라왔으면 거절하고, 이미 다른 커밋으로 병합돼 있으면 오류를 내야 합니다.
- 한 실행이 여러 레포지토리를 고치면, 바뀐 레포지토리마다 한 번씩 따로 부릅니다. `run.dir`, `run.base`, `run.sha`, `run.approved`가 그 레포지토리의 것입니다. 끝난 것은 다시 부르지 않지만, 도중에 앱이 꺼졌을 수 있으니 `pr`과 `merge`는 두 번 불려도 괜찮아야 합니다.
- 레포지토리는 `origin` 주소를 보고 찾습니다. `settings.url`과 서버가 같거나, 서버 이름의 한 부분이 확장 이름이면(`gitlab.example.com`의 `gitlab`) 그 확장입니다. 둘 이상 맞으면 사람이 고릅니다. 레포지토리 화면에서 직접 고를 수도 있습니다.

기준이 되는 규격은 [`host.yml`](../crates/weir-core/src/host.yml) 하나입니다.

## 도구 상자

`weir.mjs`에 있습니다. Python의 `weir.py`에도 같은 이름으로 있고, `throw retry(글)`만 `raise Retry(글)`입니다.

| | |
| --- | --- |
| `http(url, { json, method, headers })` | JSON을 묻고 받습니다. 오류를 읽을 수 있는 글로 바꾸고 `error.status`를 줍니다. 토큰이 새지 않도록 다른 서버로 넘어가지 않습니다 |
| `command("git", ["log"], { cwd })` | 프로그램을 돌립니다. 셸을 거치지 않아서 제목이 명령이 될 수 없습니다 |
| `push(run)` | 이 실행의 브랜치만 안전하게 올립니다 |
| `ending(로그)` | 로그의 끝부분만, 색과 숨은 글자를 빼고 줍니다. 오류에 붙일 때 쓰세요 |
| `new Wait(초, 이유)` · `retry(글)` | 나중에 다시 부르기 · 다시 해 볼 만한 오류 |

## 프록시와 인증서

- **인증서.** 이 맥의 키체인에 있는 인증서를 그대로 믿습니다. Node 24.6 이상이 필요하고, 더 낮으면 셸 설정에 `NODE_EXTRA_CA_CERTS`를 적으세요.
- **프록시.** 셸 설정의 `HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`를 확장과 에이전트에게 넘깁니다. Node의 `fetch`는 `NODE_USE_ENV_PROXY=1`이 있어야 프록시를 쓰니, 필요하면 `run: [env, NODE_USE_ENV_PROXY=1, node, main.mjs]`로 적으세요.
- **`http://` 주소.** 토큰이 암호화되지 않은 채 지나가서 보통은 막습니다. 공통 설정의 `url`이고 사람이 화면에서 괜찮다고 표시했을 때만 됩니다.

## extension.yml의 나머지

- 설정 타입: `string`, `text`(여러 줄), `number`, `boolean`, `list`, `object`, `secret`. `enum`을 적으면 고르는 칸이 됩니다.
- 비밀값은 `settings`에 `type: secret`으로 제목과 설명을 달고 `permissions.secrets`에도 적습니다. 값은 `call.secrets`로 옵니다. `config`의 `secret`은 파이프라인마다 저장한 비밀값의 **이름**을 고르게 하고, 그 값은 `call.config`에 들어 옵니다. 확장은 자기 비밀값과 주인 없는 비밀값만 쓸 수 있습니다.
- `title`, `description`, `help`는 `{ ko: …, en: … }`로 두 언어를 적을 수 있습니다.
- 파이프라인에서는 `tickets/ticket@1`처럼 **이름/id@주 버전**으로 씁니다. 쓰는 쪽을 깨는 변경이면 주 버전을 올리세요.

## 다른 언어

한 줄을 읽고 몇 줄을 쓰면 됩니다. `id`가 붙은 줄이 끝입니다. 이름은 트리거가 `poll:`, 스텝이 `run:`, 알림이 `notify:`, 실행기가 `agent:`로 시작합니다.

```
→ {"id":1,"method":"poll:ticket","params":{"config":{…},"settings":{…},"secrets":{…},"cursor":null,"dry_run":false,
     "context":{"run_id":null,"step_id":null,"attempt":1,"idempotency_key":"…"}}}
← {"log":"3건 확인"}
← {"emit":{"id":"142","data":{"title":"부분 환불"}}}
← {"id":1,"result":{"cursor":"142"}}
```

`result` 대신 쓸 수 있는 것: `{"id":1,"error":{"message":"…","retry":true}}`, `{"id":1,"wait":{"seconds":60,"reason":"…"}}`. 취소하면 `{"cancel":1}`이 옵니다. JSON이 아닌 줄과 표준 오류는 로그가 됩니다. 한 줄은 8MB까지입니다. 점검할 때 예시의 `http`와 `commands`는 `params.example`로 옵니다. 규격 번호 `api: 1`은 앱을 올려도 계속 됩니다.

## 점검이 보는 것

`weir ext check`는 `extension.yml`을 읽고, 항목마다 예시가 있는지, 예시대로 결과가 나오는지, 같은 입력에 같은 `id`를 내는지, 취소하면 멈추는지, 코드 저장소라면 인터페이스를 다 갖췄는지 봅니다.

## 알아 둘 한계

- 비밀값은 `permissions.secrets`에 적은 것만 전달하지만, 인터넷과 명령은 **알려 줄 뿐 막지 못합니다.** 믿을 수 있는 확장만 설치하세요.
- 밖에서 Weir를 부르는 웹훅은 아직 없습니다. 노트북은 밖에서 닿지 않으므로 `poll`로 만드세요.
- `runners`는 시험 단계라 규격이 바뀔 수 있습니다. 여러 레포지토리를 고치는 실행이면 `along`에 `dir` 옆의 다른 복사본들이 있습니다.
