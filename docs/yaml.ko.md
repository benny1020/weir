# 파일 규격

[English](yaml.md)

설정은 모두 `~/Weir` 안의 파일입니다. 앱도 같은 파일을 읽고 쓰며, 여러분이 적은 주석과 띄어쓰기를 지킵니다. 모르는 항목은 줄 번호와 함께 오류가 됩니다. 조용히 무시되는 설정은 없습니다. 앱 없이 확인하려면 `weir check`(폴더 전체)나 `weir check pipeline.yml`.

```
~/Weir/
  AGENTS.md, CLAUDE.md          Claude Code와 Codex가 읽는 안내서. Weir가 씁니다
  weir.yml                      이름, 언어, 모델 연결(키 없음)과 접속 방식, 팀 규칙, 확장의 공통 설정
  pipelines/shop.yml            파이프라인마다 파일 하나
  agents/architect/1.yml        버전마다 파일 하나. 한 번 쓴 버전은 바뀌지 않습니다
  standards/development/1.yml   모든 레포지토리가 지켜야 할 표준
  repositories/shop.yml         경로, 기준 브랜치, 명령, 보호 경로, 코드 저장소
  rules/code-style.md           에이전트가 읽는 문서
  extensions/github/1.0.0/      설치한 확장
```

파일을 고쳐도 도는 파이프라인은 바뀌지 않습니다. **배포**하면 그 시점의 파이프라인, 에이전트, 규칙, 확장 버전을 한 묶음으로 저장하고, 실행은 그 묶음만 씁니다.

## 파이프라인

```yaml
version: 1
name: 개발
description: 무엇을 위한 것인지
extends: development@1             # 바탕으로 삼을 팀 표준
repository: shop                   # any는 시작할 때 고름, 코드가 없는 일이면 생략
instructions: 여기의 모든 에이전트에게 전할 말
context: [rules/code-style.md]
limits: { cost_usd: 30 }           # 실행 하나가 여기에 닿으면 멈추고 묻습니다. Codex의 비용은 세지 못합니다
triggers:
  - use: core/manual
  - use: core/schedule
    with: { cron: "0 9 * * 1-5" }
  - use: github/issue@1            # 확장/id@주 버전. 직접 만든 것도 똑같습니다
    with: { repo: owner/name, label: weir }
    inputs: { title: "${{ event.title }}", request: "${{ event.body }}" }
    start_from: now                # existing이면 이미 있던 것도 시작
notify:
  - use: core/desktop
  - use: http-notify/post@1
    with: { url: SLACK_WEBHOOK }   # 저장한 비밀값의 이름
    on: [waiting, failed]          # waiting, failed, done. 생략하면 모두
steps: []
```

## 스텝

모든 스텝에 쓸 수 있는 항목:

| 항목 | 뜻 |
| --- | --- |
| `id`, `name`, `group` | `id`로 서로를 가리킵니다. `group`이 같은 스텝은 지도에서 함께 섭니다 |
| `use` | `core/agent`, `core/approval`, `core/command`, `core/http`, `core/ask`, `core/wait`, 또는 `확장/id@1` |
| `when` | 참일 때만 실행합니다. 예: `${{ !change.small }}` |
| `on_fail` | `{ back_to: design, max: 2, then: ask }`. `max`번까지 되돌아가고, 그래도 안 되면 사람에게 묻거나 멈춥니다(`then: stop`) |
| `mode: observe` | 실패를 적기만 하고 막지 않습니다. 새 검사를 시험할 때 씁니다 |
| `limits` | `{ minutes: 20, cost_usd: 5 }` |
| `lock`, `after` | 팀 표준에서 씁니다. 아래에 있습니다 |

**core/agent**

```yaml
- id: review
  use: core/agent
  agents:
    - architect@1
    - use: security-reviewer@2
      add:                         # 이 스텝에서만 더할 것
        instructions: 결제부터 보세요
        context: [docs/payment.md]
        effort: xhigh
        harness: { require: [risks] }   # 더 엄격하게만 할 수 있습니다
  run: parallel                    # 또는 sequence
  pass: all                        # 또는 any. 한 명만 통과라고 해도 됩니다
  instructions: 이 스텝에서 할 일
  input: ["${{ steps.impact.output }}"]   # 생략하면 앞의 결과 모두
  writes: code                     # 코드를 바꿀 수 있음. 생략하면 읽기만
  save_as: docs/plans/${{ run.id }}.md    # 산출물을 레포지토리 파일로 남기기
```

앞으로 돌려보낼 수 있는 스텝(`on_fail.back_to`)이나 `pass`를 적은 스텝에서는 에이전트마다 `pass`나 `fail`을 꼭 내야 합니다. 안 내면 같은 대화에서 다시 묻고, 그래도 없으면 스텝이 실패합니다. 다른 스텝의 리뷰어에게도 똑같이 하려면 하네스에 `require: [verdict]`를 적으세요.

**core/approval**

```yaml
- id: approve
  use: core/approval
  show: [design, review]           # 사람에게 보여 줄 산출물
  chat_with: design                # 옆에서 대화할 에이전트의 스텝
  seats: risk                      # 1(기본), 0, risk(위험한 변경일 때만)
  due: 1d                          # 기한. 한 시간 전에 다시 알립니다
  undo_window: 60                  # 취소할 수 있는 시간(초). 밖을 바꾸는 스텝 앞이면 60, 아니면 0
```

**나머지**

```yaml
- { id: test, use: core/command, with: { run: "${{ repository.commands.test }}", env: { CI: "1" } } }
- { id: hook, use: core/http, with: { url: https://example.com/x, method: POST, body: { id: "${{ run.id }}" } } }
- { id: which, use: core/ask, with: { question: 어느 지역인가요?, options: [서울, 부산] } }
- { id: later, use: core/wait, with: { for: 30m } }
```

비공개 패키지 저장소의 비밀번호처럼 명령에 비밀값이 필요하면 `secrets`에 적습니다.

```yaml
- id: test
  use: core/command
  with:
    run: ./gradlew test
    secrets: { REGISTRY_PASSWORD: registry }     # 변수 이름: 저장한 비밀값의 이름
```

그 명령만 변수로 받고, 로그와 결과에서는 가려집니다. 어디로 가는지는 배포할 때 보여 줍니다. **에이전트가 쓴 테스트도 함께 도는 명령이라 이 값을 읽을 수 있습니다.** 읽기 전용 계정을 쓰고, 필요한 스텝에만 넣으세요.

`run`은 셸 명령입니다. 실행에서 나온 값은 명령에 끼워 넣지 않고 `env`를 통해 변수로만 전달합니다. 그래서 밖에서 온 글이 명령이 될 수 없습니다.

```yaml
- id: authenticated
  use: core/http
  with:
    url: https://example.com/x
    secrets:
      X-API-Key: api_key
```

`with.secrets`의 키에는 헤더 이름(`X-API-Key`)을, 값에는 미리 저장한 비밀값의 이름(`api_key`)을 적습니다. `core/http`는 비밀값을 하나라도 헤더로 보내면 리다이렉트를 따라가지 않습니다. 이때 주소는 `https://`로 시작해야 하고, 호스트는 값으로 만들지 않고 직접 적어야 합니다.

PR은 어느 코드 저장소에서나 같은 스텝으로 만듭니다.

```yaml
- { id: pr, use: host/pr@1, when: "${{ repository.host }}", with: { draft: true } }
- { id: checks, use: host/checks@1, when: "${{ repository.host }}", on_fail: { back_to: build, max: 2 } }
- { id: merge, use: host/merge@1, when: "${{ repository.host }}", with: { method: squash } }   # squash, merge
```

레포지토리의 `origin` 주소를 보고 `github`나 `gitlab` 확장이 일합니다. 주소로 알 수 없으면 레포지토리에 `host: gitlab`을 적습니다(`none`이면 쓰지 않음). `when`을 달면 코드 저장소가 없는 레포지토리에서는 건너뜁니다.

`github/token`처럼 앞에 이름이 붙은 비밀값은 그 확장(`github`)만 쓸 수 있습니다. 모델 연결의 키는 여기서 아예 쓸 수 없습니다. 파이프라인이 비밀값을 어떤 곳에 처음 보내게 되면, 배포할 때 사람이 확인해야 합니다.

### 레포지토리가 여럿일 때

시작할 때 같이 고칠 레포지토리를 더하면, 같은 파이프라인이 이렇게 돕니다. YAML에 적을 것은 없습니다.

| 스텝 | 어디에서 |
| --- | --- |
| `core/agent` | 모두 함께 봅니다. 일하는 레포지토리의 파일은 `src/x`, 다른 레포지토리의 파일은 `../common/src/x`입니다 |
| `repository.`를 읽는 명령(`${{ repository.commands.test }}`) | 레포지토리마다 자기 값으로 한 번씩, 병합하는 순서대로. 하네스의 `before`와 `checks`도 같습니다 |
| 직접 적은 명령(`npm test`) | 일하는 레포지토리에서만 |
| `host/pr`, `host/checks`, `host/merge` | 바뀐 레포지토리마다. 결과는 일하는 레포지토리의 것이고, `output.all`에 모두 있습니다 |
| `save_as` | 일하는 레포지토리에 |

`allow_paths`, `deny_paths`, `protected`는 레포지토리마다 그 안의 경로로 봅니다. 아래의 `repository.*`와 `run.sha`는 일하는 레포지토리의 값이고, `change.*`는 모두 합친 값입니다. 둘 이상이 함께 바뀌면 `change.small`은 늘 거짓이고 위험도는 `low`가 되지 않습니다.

## 값

`${{ }}` 안에는 경로, 글자, 숫자, `== != < > <= >= && || !`, `contains(a, b)`만 쓸 수 있습니다. 코드를 부르거나 파일을 읽지 못합니다.

| 경로 | 내용 |
| --- | --- |
| `steps.<id>.output` | 산출물의 `title`, `conclusion`, `body`, `files`, `risks` 등, 또는 확장이 돌려준 값 |
| `event.*` | 트리거가 보낸 값. 에이전트에게는 지시가 아닌 자료로 전달됩니다 |
| `run.id`, `run.title`, `run.branch`, `run.triggered` | 이 실행 |
| `change.small` | 파일 3개 이하(`weir.yml`의 `small_files`), 200줄 이하, 보호 경로 없음, 줄 수를 셀 수 없는 파일 없음, 사람이 직접 시작함 |
| `change.risk` | `low`, `medium`, `high`. 파일이 적어도 의존성이나 빌드 파일(`package.json`, 잠금 파일, `build.gradle`, `Dockerfile` 같은 것)을 바꾸거나 레포지토리 명령이 부르는 스크립트를 바꾸거나, 있던 테스트에서 줄을 지우면 `low`가 아닙니다. 크기와 파일 이름으로만 정하고, 내용은 읽지 않습니다. `seats: risk`여도 트리거로 시작한 일은 늘 사람이 봅니다 |
| `change.files`, `change.lines`, `change.protected` | 처음에는 조사한 목록으로, 코드를 쓴 뒤에는 실제 변경으로 계산합니다 |
| `repository.commands.*`, `repository.host` | 레포지토리의 명령, 코드 저장소의 확장 이름(없으면 빈 값) |

`repository.hots`처럼 없는 이름을 적으면 배포 전에 오류로 막습니다. 그대로 두면 빈 값으로 읽혀서 `when`이 붙은 스텝을 말없이 건너뛰기 때문입니다.

작은 변경이라 건너뛰었는데 실제 변경이 더 크면, Weir가 건너뛴 스텝을 실행한 다음 이어 갑니다. 그 뒤 검사에 실패해 스스로 되돌아갈 때는 이미 받은 계획 승인을 다시 묻지 않습니다. 사람이 돌려보내면 다시 묻습니다.

`repository: any`인 파이프라인은 직접 시작만 할 수 있습니다. 스케줄이나 티켓은 어느 레포지토리의 일인지 말해 줄 수 없기 때문입니다.

## 에이전트

```yaml
name: 개발자
runner: claude-code                # claude-code, codex, 또는 실행기 확장
model: claude-opus-5-6
effort: high                       # low, medium, high, xhigh, max
connection: llm-gateway        # weir.yml의 연결, 또는 앱 로그인이면 login. 생략하면 weir.yml의 access대로
instructions: |
  승인된 계획대로 구현하세요.
context:
  - rules/code-style.md
  - { name: 용어집, text: 주문을 구매라고 부르지 않습니다 }
  - { name: API, url: https://example.com/openapi.json }
tools: [WebSearch]                 # 더 쓸 Claude Code 도구
mcp:
  jira: { command: node, args: [/path/to/your/jira-mcp.mjs], allow: [get_issue], secrets: { JIRA_TOKEN: JIRA_TOKEN } }
limits: { minutes: 30, cost_usd: 5 }
harness:
  before: [npm ci]                 # 먼저 돌리고 결과를 에이전트에게 줍니다
  checks:                          # 통과해야 끝낼 수 있습니다
    - { name: 린트, run: "${{ repository.commands.lint }}" }
    - ./scripts/check.sh           # WEIR_RESULT와 WEIR_CHANGED를 읽을 수 있습니다
  max_rounds: 3                    # 실패를 돌려주는 횟수. 생략하면 2
  allow_paths: ["src/**", "test/**"]
  deny_paths: [".github/**"]       # 여기를 바꾸면 되돌립니다
  max_files: 20
  max_lines: 800
  network: false                   # 에이전트가 부른 명령의 인터넷. Weir가 돌리는 테스트는 늘 됩니다
  require: [risks, checks]         # 산출물에서 비워 두면 안 되는 항목
```

파일에 무엇을 적든 늘 지키는 것: 있던 테스트를 지울 수 없고, 키나 토큰이 변경에 섞일 수 없고, 복사본 밖에 쓸 수 없습니다.

모델에 가는 길은 `weir.yml`에 있습니다. 키는 여기 적지 않고 앱이 키체인에 넣습니다.

```yaml
connections:
  - { id: llm-gateway, name: LLM 게이트웨이, provider: claude, base_url: https://llm.example.com/anthropic, monthly_usd: 200 }
access: { claude: llm-gateway }  # Claude Code 에이전트 모두. 생략하면 앱 로그인. OpenAI 쪽은 openai
```

## 레포지토리와 확장 설정

```yaml
# repositories/shop.yml
name: shop
path: ~/work/shop
base: main
commands: { test: npm ci && npm test }   # test만 있으면 됩니다. lint, build, install은 있으면 씁니다
protected: ["src/payment/**"]
readable: [~/.npmrc]                     # 홈 폴더에서 더 읽어도 되는 곳. 나머지는 닫혀 있습니다
writable: [~/.testcontainers]            # 읽고 쓰기까지 되는 곳
instructions: 컨트롤러에는 업무 규칙을 두지 않습니다
context: [docs/architecture.md]          # 늘 읽을 문서. CLAUDE.md와 AGENTS.md는 적지 않아도 읽습니다
host: gitlab                             # 생략하면 origin 주소로 찾습니다
```

에이전트는 레포지토리의 `CLAUDE.md`와 `AGENTS.md`를 기준 브랜치에서 읽습니다. `@docs/style.md`처럼 불러오는 파일도 따라가고, 하위 폴더의 것은 그 폴더를 고칠 때 읽습니다.

```yaml
# weir.yml
extensions:
  gitlab: { url: https://gitlab.example.com }   # 앱의 확장 화면에서 채웁니다. 토큰은 키체인에 있습니다
trees: ~/weir-work                              # 실행마다 작업 폴더가 생길 곳. 생략하면 ~/.weir/trees. 공백이 없는 경로가 좋습니다
max_runs: 4                                     # 동시에 도는 실행
max_agents: 4                                   # 동시에 일하는 에이전트
```

명령은 `TMPDIR`로 실행마다 다른 임시 폴더를, `WEIR_RUN`으로 실행 번호를 받습니다. 테스트가 포트를 열면 겹치지 않게 쓰세요: `PORT=$((4000 + WEIR_RUN % 1000)) npm test`.

## 팀 표준

표준은 다른 파이프라인이 `extends`로 바탕을 삼는 파이프라인입니다. 여러분의 파이프라인에서 같은 `id`를 쓰면 표준의 스텝에 설정을 더하고, `after: <id>`를 쓰면 그 뒤에 새 스텝을 끼웁니다.

`lock: true`인 스텝은 빼거나 옮길 수 없고, `observe`로 바꾸거나 `when`을 달 수 없고, 리뷰어를 줄이거나 `pass`를 느슨하게 할 수 없습니다. 어기면 배포할 때와 실행을 시작할 때 오류가 납니다.
