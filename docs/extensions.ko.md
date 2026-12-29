# 확장 만들기

[English](extensions.md)

트리거, 스텝, 알림은 모두 **확장**입니다. 확장은 폴더 하나입니다. `extension.yml`에 이름과 설정 항목을 적고, 어떤 언어로든 프로그램 하나를 두면 됩니다. Weir는 필요할 때마다 그 프로그램을 한 번 부르고, 표준 입출력으로 JSON을 한 줄씩 주고받습니다. 설정 화면은 `extension.yml`을 보고 Weir가 알아서 그립니다.

함께 들어 있는 `github`, `jira-ticket`, `http-notify`도 똑같은 방식으로 만들었습니다. [`extensions/`](../extensions)에서 그대로 읽어 볼 수 있습니다.

## 5분 만에 만들기

앱의 **확장 → 직접 만들기**를 누르거나 터미널에서:

```bash
weir ext new deploy-event --kind trigger --lang js
```

바로 돌아가는 예시가 생깁니다.

```
deploy-event/
  extension.yml                이름, 버전, 설정 항목, 필요한 권한
  main.mjs                     하는 일
  weir.mjs                     통신을 대신해 주는 파일 하나 (설치할 패키지 없음)
  fixtures/item.example.json   시험에 쓸 입력과 기대 결과
```

고친 다음 점검합니다. 앱에서 만들었으면 저장할 때마다 화면에서 다시 점검합니다.

```bash
weir ext check deploy-event
weir ext install deploy-event
```

개발 중인 확장은 **시험 실행**에서 바로 쓸 수 있습니다. 배포하는 파이프라인에는 설치한 버전만 들어갑니다. 설치본은 `~/Weir/extensions/이름/버전/`에 복사되고 고쳐지지 않으므로, 고칠 때는 `version`을 올려 다시 설치합니다.

## extension.yml

```yaml
api: 1
name: deploy-event
version: 1.0.0
title: 배포 알림
description: 배포 시스템의 실패를 업무로 만듭니다
run: [node, main.mjs]          # 이 폴더에서 실행하는 명령

triggers:
  - id: failed
    title: 배포 실패
    mode: poll
    every: 5m                  # 10초 이상
    config:                    # 이걸로 설정 화면이 만들어집니다
      url:   { type: string, title: 배포 시스템 주소, required: true }
      stage: { type: string, title: 단계, enum: [dev, prod], default: prod }
    output:                    # 파이프라인에서 ${{ event.service }}로 읽습니다
      service: { type: string }
      log:     { type: text }

permissions:
  network: [deploy.example.com]   # 설치하는 사람에게 보여 줍니다
  secrets: [DEPLOY_TOKEN]         # 여기 적은 비밀값만 전달합니다
  commands: []                    # 이 컴퓨터에서 부르는 명령
```

- 종류는 `triggers`, `steps`, `notifiers`, `runners`이고 한 확장에 여러 개를 넣어도 됩니다.
- 설정 타입: `string`, `text`(여러 줄), `number`, `boolean`, `list`, `object`, `secret`. `enum`을 적으면 고르는 칸이 됩니다. `secret`은 저장한 비밀값의 **이름**을 고르게 하고, 확장에는 값을 넘깁니다. 확장은 자기 비밀값과 주인 없는 비밀값만 쓸 수 있고, 다른 확장의 것이나 모델 연결의 키는 쓸 수 없습니다.
- `title`, `description`, `help`는 `{ ko: …, en: … }`로 두 언어를 적을 수 있습니다.
- 파이프라인에서는 `deploy-event/failed@1`처럼 **이름/id@주 버전**으로 씁니다. 쓰는 쪽을 깨는 변경이면 주 버전을 올리세요.

## 트리거

몇 분마다 불리고, 지금 보이는 것을 `id`와 함께 모두 내보냅니다. **같은 `id`로는 한 번만 시작합니다.** 무엇을 이미 처리했는지 기억하지 않아도 됩니다.

```js
import { extension, http } from "./weir.mjs";

extension({
  async "poll:failed"({ config, secrets, cursor, emit, log }) {
    const list = await http(`${config.url}/api/deploys?status=failed`, { headers: { authorization: `Bearer ${secrets.DEPLOY_TOKEN}` } });
    log(`${list.length}건 확인`);
    for (const d of list) emit({ id: `${d.id}`, data: { service: d.service, log: d.log } });
    return { cursor: list.at(-1)?.id ?? cursor };   // 다음 번에 cursor로 돌아옵니다
  },
});
```

- 트리거를 처음 켤 때 이미 있던 것은 "본 것"으로만 적고 시작하지 않습니다. 있던 것도 시작하려면 파이프라인에 `start_from: existing`을 적으세요.
- 같은 티켓이 다시 그 상태가 되었을 때 또 시작하고 싶으면 `id`에 상태나 시각을 넣으세요. 예: `ORDER-142:개발 준비:2026-01-05`.
- 밖에서 온 글은 에이전트에게 지시가 아닌 **자료**로 전달됩니다.

파이프라인에서 쓰기:

```yaml
triggers:
  - use: deploy-event/failed@1
    with: { url: https://deploy.example.com }
    inputs:
      title: "${{ event.service }} 배포 실패"
      request: "로그를 보고 원인을 찾아 고쳐 주세요.\n${{ event.log }}"
```

## 스텝

```js
extension({
  async "run:notes"({ config, dry_run, context, log }) {
    if (dry_run) return { output: { url: null } };          // 시험 실행에서는 밖을 바꾸지 않습니다
    const page = await http(`${config.url}/pages`, { method: "POST", headers: { "idempotency-key": context.idempotency_key }, body: JSON.stringify({ title: config.title }) });
    return { output: { url: page.url } };                    // 다음 스텝에서 ${{ steps.<id>.output.url }}
  },
});
```

- 밖에 무언가를 보내거나 쓰거나 지우면 `extension.yml`에 **`changes_outside: true`**를 적으세요. 그러면 자동으로 다시 부르지 않고, 앱이 중간에 꺼졌을 때 혼자 반복하는 대신 "됐는지"를 사람에게 묻고, 앞의 승인을 60초 동안 취소할 수 있습니다.
- `context.idempotency_key`는 같은 스텝을 다시 부를 때 같은 값입니다. 받는 쪽이 지원하면 중복을 막는 데 쓰세요.
- 아직 준비가 안 됐으면 기다리게 할 수 있습니다: `return new Wait(60, "검사가 끝나길 기다림")`. 60초 뒤에 다시 부릅니다. 앱을 껐다 켜도 이어집니다.
- 잠깐의 문제면 `throw retry("…")`. 간격을 늘려 가며 세 번까지 다시 부릅니다. 그 밖의 오류는 바로 실패합니다.
- `run`에 이 실행의 정보가 옵니다: `title`, `request`, `event`, 레포지토리가 있으면 `dir`(작업 복사본), `branch`, `base`, `sha`, `approved`(사람이 마지막으로 승인한 커밋). `report`는 Weir가 PR에 적는 글입니다.

## 알림

```js
extension({
  // event.kind: waiting(결정할 일), failed, done
  async "notify:send"({ config, event }) { … },
});
```

## 다른 언어

한 줄을 읽고 몇 줄을 쓰면 됩니다. `id`가 붙은 줄이 끝입니다.

```
→ {"id":1,"method":"poll:failed","params":{"config":{…},"secrets":{…},"cursor":null,"dry_run":false,
     "context":{"run_id":null,"step_id":null,"attempt":1,"idempotency_key":"…"}}}
← {"log":"3건 확인"}
← {"emit":{"id":"142","data":{"service":"order"}}}
← {"id":1,"result":{"cursor":"142"}}
```

`result` 대신 쓸 수 있는 것: `{"id":1,"error":{"message":"…","retry":true}}`, `{"id":1,"wait":{"seconds":60,"reason":"…"}}`. 취소하면 `{"cancel":1}`이 옵니다. JSON이 아닌 줄과 표준 오류는 로그가 됩니다. 한 줄은 8MB, 한 번에 내는 이벤트는 1000개까지입니다. 규격 번호 `api: 1`은 앱을 올려도 계속 됩니다.

## 점검이 보는 것

`weir ext check`는 예시 입력마다 실제로 불러 보고, 결과가 `expect`나 `emits`(이벤트 수)와 맞는지, 같은 입력에 같은 `id`를 내는지, 취소하면 멈추는지, 적지 않은 비밀값을 요구하지 않는지 봅니다.

## 알아 둘 한계

- 비밀값은 `permissions.secrets`에 적은 것만 전달하지만, 인터넷과 명령은 **알려 줄 뿐 막지 못합니다.** 믿을 수 있는 확장만 설치하세요.
- 밖에서 Weir를 부르는 웹훅은 아직 없습니다. 노트북은 밖에서 닿지 않으므로 `poll`로 만드세요.
- `runners`(에이전트를 다른 방식으로 돌리기)는 시험 단계라 규격이 바뀔 수 있습니다.
