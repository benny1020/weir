<h1 align="center"><img src="docs/images/icon.svg" alt="" width="72" valign="middle" /> Weir</h1>

<p align="center">
  <img src="https://img.shields.io/badge/license-Apache--2.0-2E69F5?style=flat" alt="라이선스: Apache 2.0" />
  <img src="https://img.shields.io/badge/macOS-13%2B-444?style=flat" alt="macOS 13 이상" />
  <img src="https://img.shields.io/badge/Rust%20%2B%20Tauri%20%2B%20React-107569?style=flat" alt="Rust, Tauri, React로 만듦" />
</p>

<p align="center"><sub><a href="README.md">English</a> · <b>한국어</b></sub></p>

<h2 align="center">에이전트가 일하고, 중요한 곳에서 사람이 결정합니다</h2>

<p align="center">
  위어(weir)는 강물의 높이를 고르게 맞추는 낮은 보입니다. 이 앱은 팀의 개발 품질을 고르게 맞춥니다.<br />
  누가 요청했든 어떤 모델이 썼든, 모든 변경이 같은 단계를 거칩니다.
</p>

<p align="center">
  <img src="docs/images/ko/run.gif" alt="파이프라인 지도 위의 실행. 에이전트가 스텝을 따라 일하고 승인에서 멈춥니다." width="960" />
</p>

누가 분석하고, 누가 설계하고, 누가 검토하고, 무엇을 통과해야 하고, 어디서 사람이 정하는지를 파이프라인으로 만듭니다. Weir는 여러분의 Claude Code나 Codex로 별도 복사본에서 일을 시키고, 여러분이 필요할 때 멈춥니다. 맥 앱입니다. 설정과 기록과 키는 이 컴퓨터에 남습니다. 에이전트는 여러분이 고른 모델과 이야기하고, Weir 자체는 다른 곳으로 아무것도 보내지 않습니다.

## 어떻게 돌아가나

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/ko/overview-dark.svg" />
    <img src="docs/images/ko/overview-light.svg" alt="위: 요청이 설계, 계획 승인, 개발, 테스트, 리뷰, PR과 CI, 최종 승인을 거쳐 병합됩니다. 아래: 에이전트는 내 맥에 따로 만든 작업 폴더에서 돕니다." width="960" />
  </picture>
</p>

- **에이전트는 서버가 아니라 내 맥에서 돕니다.** 스텝이 시작되면 Weir가 맥에 설치된 Claude Code나 Codex를 프로세스로 띄웁니다. 한 스텝에 여러 명을 동시에 띄울 수도 있습니다. 일을 끝내면 결과를 남기고 종료합니다. 나중에 말을 걸거나 고치라고 돌려보내면 하던 대화를 이어 갑니다.
- **실행마다 작업 폴더가 따로 있습니다.** Git worktree로 만든 코드 복사본입니다. 에이전트는 그 안에서만 일하고, 리뷰하는 에이전트는 읽기만 합니다. 실행이 완료되면 폴더는 지우고 브랜치는 남깁니다.
- **되돌리기 어려운 일은 에이전트에게 맡기지 않습니다.** 테스트, 커밋, PR, 병합은 Weir가 하고, 승인은 사람이 버튼으로만 합니다.

| 부분 | 하는 일 | 있는 곳 |
| --- | --- | --- |
| 엔진 | 순서, 되돌아가기, 승인, 기록 | [`crates/weir-core`](crates/weir-core) |
| 화면 | 지도, 대화, 승인 버튼 | [`apps/desktop`](apps/desktop) |
| 확장 | 티켓, GitHub, GitLab, 알림처럼 밖과 이어지는 일 | [`extensions`](extensions) |
| 설정 | 파이프라인, 에이전트, 규칙. 모두 파일입니다 | `~/Weir` |

[더 자세한 구조 →](docs/architecture.md)

## 할 수 있는 일

<table>
<tr>
<td width="42%" valign="middle">

### 대화하며 승인하기

계획이 앞에 있고 옆에는 그걸 쓴 에이전트가 있습니다. 정말 사람이 정해야 할 것만 고르면 됩니다. 마음에 안 드는 점을 말하면 무엇이 어떻게 바뀌는지 그대로 보여 주고, 받을지 말지는 여러분이 정합니다. 대화로는 승인되지 않습니다. 승인은 버튼으로만, 지금 보고 있는 그 버전과 커밋에 대해서만 됩니다.

</td>
<td width="58%"><img src="docs/images/ko/approve.gif" alt="선택지를 고르고, 대화로 고쳐 달라고 하고, 적용한 뒤 승인하는 모습" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### 그림에서 에이전트를 눌러 대화하기

실행을 열면 파이프라인 그림이 나옵니다. 끝난 스텝은 초록으로 걸린 시간과 함께 보이고, 위의 막대가 어디까지 왔는지 말해 줍니다. 에이전트를 누르면 바로 옆에서 대화합니다. 몇 주 전에 끝난 실행이라도 그때의 세션을 이어서, 무엇을 읽고 답하는지 보여 주며 답합니다.

대화만으로는 아무것도 바뀌지 않습니다. 고칠 것이 있으면 버튼으로 그 스텝에 돌아갑니다. 한 일은 그대로 두고 필요한 곳만 바꾼 다음, 뒤의 검사와 승인을 다시 거칩니다.

이력은 파이프라인별로 모입니다. 버전을 바꾼 뒤 사람이 되돌린 비율과 걸린 시간이 나아졌는지 나란히 볼 수 있습니다.

</td>
<td><img src="docs/images/ko/talk.gif" alt="이력에서 끝난 실행을 열고, 그림에서 개발자 에이전트를 눌러 묻고, 제안한 변경을 그 스텝에서 고치는 모습" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### 에이전트는 지침, 컨텍스트, 하네스

에이전트마다 정할 것은 셋뿐입니다. 무엇을 할지, 무엇을 읽을지, 무엇을 지켜야 하는지. 나머지는 알맞은 기본값이 있고, 필요할 때만 펼칩니다.

하네스는 에이전트가 잊을 수 있는 부탁이 아니라 Weir가 직접 확인하는 한계입니다. 통과해야 할 명령과 건드리면 안 되는 경로를 정하면, 어긋날 때 에이전트에게 돌려보내고 모두 지켜야 다음으로 갑니다.

</td>
<td><img src="docs/images/ko/harness.gif" alt="에이전트의 지침, 컨텍스트, 하네스를 정하고, 끝난 스텝의 확인 결과를 보는 모습" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### 지도가 곧 파이프라인

줄마다 누가 움직이는지 보입니다. 사람, 에이전트, 자동입니다. 선 위에서 스텝을 넣고, 돌리기 전에 흐름을 재생해 보고, 도는 동안에도 같은 지도로 봅니다. 그 밑에는 읽기 쉬운 YAML 파일 하나가 있습니다. 어느 쪽을 고쳐도 다른 쪽이 따라오고, 주석도 그대로 남습니다.

</td>
<td><img src="docs/images/ko/edit.gif" alt="지도에서 스텝을 넣고, 흐름을 재생하고, YAML을 보는 모습" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### 트리거와 스텝을 직접 만들기

티켓을 지켜보다가 시작하는 트리거, 결과를 남기는 스텝, 메신저 알림, 직접 쓰는 코드 저장소까지 직접 붙입니다. 인터페이스의 메서드 하나만 채우면 설정 화면, 비밀값, 중복 막기, 재시도는 Weir가 합니다. JavaScript와 Python은 틀을 만들어 주고, 다른 언어로도 됩니다. 예시를 적어 두면 네트워크 없이 저장할 때마다 점검합니다.

[쓰고 있는 시스템 붙이기 →](docs/extensions.ko.md)

</td>
<td><img src="docs/images/ko/extend.gif" alt="트리거를 만들고, 점검하고, 시험하는 모습" width="100%" /></td>
</tr>
<tr>
<td valign="middle">

### 첫날부터 작동하는 파이프라인

네 개가 배포까지 된 상태로 들어 있습니다. 팀 표준 개발, Anthropic 개발 프로세스, Claude Code 팀, OpenAI 하네스 방식입니다. **새 업무**에서 방식마다 스텝이 몇 개이고 사람이 몇 번 승인하는지 보고, 레포지토리만 고르면 돌아갑니다. 만들거나 배포할 것이 없습니다.

OpenAI와 Anthropic의 방식은 공개된 글을 우리가 옮겨 엮은 것이고, 저마다 출처를 달았습니다. 템플릿으로는 Symphony와 문서 단계 방식도 있습니다. 표준이 잠근 스텝은 어느 레포지토리에서도 약하게 할 수 없습니다.

</td>
<td><img src="docs/images/ko/ready.gif" alt="새 업무에서 레포지토리를 고르고, 들어 있는 파이프라인을 하나씩 보는 모습" width="100%" /></td>
</tr>
</table>

**그 밖에**

- **지적을 들고 되돌아가기.** 리뷰, 테스트, CI가 안 된다고 하면 그 내용을 들고 앞 스텝으로 돌아가 다시 만듭니다. 다시 검토할 때는 지난번 지적이 풀렸는지부터 봅니다. 정한 횟수를 넘으면 사람을 부르고, 사람은 덧붙일 말만 적으면 됩니다.
- **조용히 지나가지 않는 검사.** 리뷰어가 통과인지 실패인지 말하지 않으면 통과가 아닙니다. 조건에 없는 이름을 적으면 배포 전에 막고, 의존성이나 빌드 설정, 있던 테스트를 건드린 변경은 작아도 사람에게 보입니다.
- **병합과 충돌.** 다른 사람이 먼저 바꿔 충돌하면 최신 코드를 가져와 에이전트가 풀게 합니다. 이미 병합된 일도 앞 스텝으로 돌아가 이어 고칠 수 있습니다. 최신 코드에서 시작해 PR을 새로 만듭니다.
- **GitHub와 GitLab, 직접 운영하는 GitLab도.** 파이프라인에는 "PR 만들기"라고만 적혀 있습니다. 레포지토리가 있는 곳을 보고 알맞은 쪽이 일하고, 직접 운영하는 GitLab은 주소와 토큰만 한 번 넣으면 됩니다. CI가 실패하면 원인 로그까지 들고 되돌아갑니다.
- **지적을 규칙으로.** 리뷰가 찾은 문제나 여러분이 돌려보낸 이유 옆의 **규칙으로 남기기**를 누르면, 팀이나 레포지토리나 에이전트 하나의 규칙이 됩니다. 다음 실행부터 같은 실수를 하지 않습니다.
- **동시에 여러 일.** 실행마다 작업 폴더(Git worktree), 브랜치, 임시 폴더, 대화, 산출물이 따로 있습니다. 원본 폴더는 건드리지 않습니다. 한 파이프라인에 일이 몰려도 다른 파이프라인이 밀리지 않습니다.
- **닫힌 홈 폴더.** 에이전트와 테스트는 자기 작업 폴더와 빌드 도구만 읽고 씁니다. 문서, 다른 레포지토리, 비밀번호가 든 설정 파일은 여러분이 열어 줄 때만 읽습니다. 비공개 패키지 저장소의 비밀번호는 필요한 테스트 스텝에만 비밀값으로 넣을 수 있습니다.
- **레포지토리의 `CLAUDE.md`와 `AGENTS.md`.** 적지 않아도 알아서 읽습니다. 하위 폴더의 것은 그 폴더를 고칠 때 읽습니다.
- **말로 만드는 파이프라인.** 파이프라인과 에이전트는 파일이고, 설정 폴더에는 AI가 읽을 안내서가 있습니다. 거기서 Claude Code나 Codex를 열고 "매일 취약점을 확인하는 파이프라인 만들어 줘"라고 하면 파일을 쓰고 스스로 검사합니다. 배포는 여러분이 지도를 보고 누릅니다.
- **나만의 에이전트.** 한 번 만들어 두고 스텝에 골라 넣습니다. 여러 명을 동시에 넣어도 됩니다. 모델과 추론 강도, 도구, MCP 서버, 한도도 에이전트마다 따로 정할 수 있고, 실제로 무엇이 전달되는지 돌리기 전에 볼 수 있습니다.
- **앱 로그인이나 API 키.** 이 컴퓨터에 로그인된 Claude Code와 Codex로 쓰거나, API 키와 직접 정한 엔드포인트로 씁니다. 설정에서 한 번 눌러 바꾸면 파이프라인은 그대로 두고 모든 에이전트가 따라 바뀝니다. 한도에 닿으면 멈추고, 바꾼 뒤 그 자리에서 이어 갑니다.
- **Claude와 OpenAI 모델.** 한쪽 모델이 쓴 것을 다른 쪽 모델이 검토하게 할 수 있습니다.
- **끊겨도 이어지는 실행.** 중간에 앱을 끄거나 전원이 나가도 다음에 켜면 맞는 스텝부터 이어 갑니다. 밖을 바꾸는 일은 묻지 않고 되풀이하지 않습니다.
- **기록.** 누가 어느 커밋에서 무엇을 결정했는지 남고, 고칠 수 없습니다.
- **옮길 수 있는 파이프라인.** 에이전트와 규칙까지 파일 하나로 내보냅니다. 키는 키체인을 떠나지 않습니다. 남이 만든 것을 가져올 때는 어떤 명령을 돌리고 비밀값을 어디로 보내는지 먼저 보여 주고, 배포는 여러분이 확인한 뒤에만 됩니다.

## 시작하기

macOS 13 이상, Git, 그리고 로그인된 [Claude Code](https://code.claude.com/docs)나 [Codex](https://developers.openai.com/codex)가 필요합니다. 함께 들어 있는 확장은 Node 20 이상으로 돌고, GitHub에는 [GitHub CLI](https://cli.github.com)로, GitLab에는 액세스 토큰으로 PR을 만듭니다.

아직 서명된 설치 파일이 없어서 한 번 빌드해야 합니다. [Rust](https://rustup.rs)가 필요하고 2분쯤 걸립니다.

```bash
git clone https://github.com/benny1020/weir && cd weir/apps/desktop
npm ci && npm run app
```

```bash
open ../../target/release/bundle/macos/Weir.app
```

계속 쓰려면 응용 프로그램 폴더로 옮기세요. **시연 먼저 보기**를 누르면 준비된 답으로 전체 흐름을 보여 줍니다. 모델을 부르지 않아 비용이 들지 않습니다. **내 할 일**에서는 Anthropic 방식의 시연도 돌려 볼 수 있습니다.

내 일에 쓰려면 이미 받아 둔 Git 폴더를 레포지토리로 더하고, 파이프라인을 고르고, 무엇이 바뀌면 좋겠는지 적은 다음 **시작**을 누르세요. [첫 변경을 끝까지 해 보기 →](docs/first-change.ko.md)

## 파이프라인은 파일입니다

```yaml
version: 1
name: 개발
repository: order-service
triggers:
  - use: core/manual
  - use: tickets/ticket@1          # 직접 만든 확장도 똑같이 씁니다
    with: { project: ORDER, status: 개발 준비 }
    inputs: { title: "${{ event.title }}", request: "${{ event.body }}" }
steps:
  - { id: design, name: 설계, use: core/agent, agents: [architect@1] }
  - id: review
    name: 설계 리뷰
    use: core/agent
    run: parallel
    agents: [architecture-reviewer@1, security-reviewer@1]
    on_fail: { back_to: design, max: 2 }
  - { id: approve, name: 계획 승인, use: core/approval, show: [design, review], chat_with: design }
  - { id: build, name: 개발, use: core/agent, writes: code, agents: [developer@1] }
  - { id: pr, name: PR 만들기, use: host/pr@1 }
```

에이전트, 규칙과 함께 `~/Weir` 폴더에 있습니다. 그 폴더를 Git에 올리면 팀과 나눌 수 있습니다. [모든 항목 →](docs/yaml.ko.md)

## 지킬 수 있는 것과 없는 것

승인은 에이전트와 파이프라인을 멈춥니다. 이 컴퓨터의 다른 프로그램까지 막지는 못합니다. 에이전트는 자기 복사본에만 쓰고 커밋, 푸시, 병합을 직접 하지 않지만, 가상 머신 안에 있는 것은 아닙니다. 병합을 확실히 지키려면 GitHub나 GitLab에서 기준 브랜치를 보호하세요. [무엇을 강제하고 어떻게 시험했나 →](docs/security.ko.md)

혼자 맥 한 대에서 쓰는 첫 버전입니다. 실제 Codex 모델로는 파이프라인 전체를 끝까지 돌리고, 끝난 실행의 에이전트와 대화해 한 스텝을 고쳐 봤습니다. Claude Code는 프로그램은 진짜, 모델은 대역으로 확인했습니다. 들어 있는 네 파이프라인, 대화, 되돌아가기, 리뷰 지적으로 돌려보내기는 두 도구로 각각 돌렸습니다. CI 실패와 병합, 충돌은 Claude Code가 개발하고 Codex가 리뷰하는 조합으로 GitHub와 GitLab에서 각각 돌렸습니다. 이때 GitHub와 GitLab도 대역입니다. [같은 검사](scripts/tools)를 직접 돌려 볼 수 있습니다. 실제 Claude 모델로는 아직 돌려 보지 못했으니 거친 곳이 있을 수 있습니다. 웹훅, 팀 서버, 서명된 설치 파일은 아직 없고, Windows와 Linux는 확인하지 않았습니다.

## 만든 방식

SQLite 위의 작은 자체 엔진을 가진 Rust 코어, Tauri 창, React 화면입니다. 실행 기록이 2,000개 쌓인 상태에서 코어는 10ms 안에 뜨고, 메모리를 20MB쯤 쓰고, 화면의 요청에 10ms 안에 답합니다. 모델에 가는 길, 모델을 돌리는 도구, 코드 저장소, 트리거와 스텝은 저마다 작은 인터페이스 뒤에 있어 하나씩 바꿔 끼울 수 있습니다. `weir serve`로 같은 화면을 브라우저에서도 볼 수 있습니다. [구조 →](docs/architecture.md) · [기여하기 →](CONTRIBUTING.md)

## 라이선스

[Apache 2.0](LICENSE). Weir는 독립 프로젝트이고 Anthropic, OpenAI와 관계가 없습니다. 템플릿은 두 곳이 공개한 내용을 옮긴 것이고 지침은 우리가 썼습니다.
