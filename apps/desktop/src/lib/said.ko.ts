// What the core says, in Korean. `{}` stands for a value, in the same order as in the English sentence.
// said.test.mjs reads the core and fails when a sentence is missing here.
export const KO: Record<string, string> = {
  // Asking for something that is not there, or not now.
  "`{}` is missing": "`{}` 값이 없습니다",
  "there is no `{}`": "`{}` 기능이 없습니다",
  "run {} does not exist": "실행 {}번이 없습니다",
  "request {} does not exist": "요청 {}번이 없습니다",
  "not found": "찾을 수 없습니다",
  "no such step": "그런 스텝이 없습니다",
  "no such agent": "그런 에이전트가 없습니다",
  "which step": "어느 스텝인지 골라 주세요",
  "this was already decided": "이미 결정한 일입니다",
  "this was already decided or is out of date": "이미 결정했거나 지난 요청입니다",
  "it already went on": "이미 다음으로 넘어갔습니다",
  "this is not approved": "아직 승인되지 않았습니다",
  "this is not waiting for you any more": "더 이상 결정을 기다리지 않습니다",
  "`{}` is not something you can do here ({})": "여기서는 `{}` 동작을 할 수 없습니다 ({})",
  "`{}` is not a way to run again": "`{}` 방식으로는 다시 할 수 없습니다",
  "only a working run can be paused": "일하는 중인 실행만 멈출 수 있습니다",
  "this run is not paused": "멈춘 실행이 아닙니다",
  "stop the run first": "먼저 실행을 중단하세요",
  "the run has not come to this step yet": "실행이 아직 이 스텝까지 오지 않았습니다",
  "the step that is going on has not stopped yet. The run is paused, so try again in a moment":
    "진행 중인 스텝이 아직 멈추지 않았습니다. 실행은 멈춰 두었으니 잠시 뒤 다시 하세요",

  // Deciding.
  "the code changed after it was shown. Look at it again first":
    "보여 드린 뒤 코드가 바뀌었습니다. 다시 보고 결정하세요",
  "the document changed after it was shown. Look at the new version first":
    "보여 드린 뒤 문서가 바뀌었습니다. 새 버전을 보고 결정하세요",
  "the document on screen is not the newest one": "화면의 문서가 최신이 아닙니다",
  "choose an answer first: {}": "먼저 골라 주세요: {}",
  "look at {} first": "먼저 {} 파일을 보세요",
  "answer every question: {}": "빠진 답이 있습니다: {}",
  "say why": "이유를 적어 주세요",
  "say why it goes on although this did not pass": "통과하지 못했는데도 넘어가는 이유를 적어 주세요",
  "say how much more this run may use": "얼마를 더 써도 되는지 적어 주세요",
  "the team standard requires this step, so it cannot be skipped": "팀 표준이 정한 스텝이라 건너뛸 수 없습니다",
  "the marks of a conflict are still in {}, so this step cannot be skipped":
    "{}에 충돌 표시가 남아 있어 이 스텝을 건너뛸 수 없습니다",

  // Talking.
  "write something first": "먼저 할 말을 적어 주세요",
  "this agent has no part in that step": "이 에이전트는 그 스텝에서 일하지 않습니다",
  "this agent has not worked on this run yet": "이 에이전트는 아직 이 실행에서 일하지 않았습니다",
  "that agent has not worked yet": "그 에이전트는 아직 일하지 않았습니다",
  "the agent is working right now. Talk to it when it is done": "에이전트가 일하는 중입니다. 끝나면 대화할 수 있습니다",
  "the agent is still answering": "에이전트가 아직 답하는 중입니다",
  "the agent is still answering. Read the answer first": "에이전트가 아직 답하는 중입니다. 답을 먼저 읽어 주세요",
  "an answer in a conversation does not stop. Try again in a moment": "답이 멈추지 않습니다. 잠시 뒤 다시 하세요",
  "another Weir is moving the runs. Talk to the agent there":
    "다른 Weir 창이 실행을 진행하고 있습니다. 그쪽에서 대화하세요",
  "there is nothing to apply": "적용할 것이 없습니다",
  "the document changed since this was proposed": "제안한 뒤로 문서가 바뀌었습니다",
  "the text to change is no longer there": "바꿀 문장이 더 이상 없습니다",

  // Starting work and repositories.
  "give the work a title or a request": "업무 제목이나 요청을 적어 주세요",
  "say what should change": "무엇이 바뀌면 좋을지 적어 주세요",
  "say which repository this work is for": "어느 레포지토리의 일인지 골라 주세요",
  "deploy this pipeline first": "먼저 파이프라인을 배포하세요",
  "this folder is not a Git repository": "Git 레포지토리가 아닌 폴더입니다",
  "repository `{}` is not registered": "`{}` 레포지토리가 등록되어 있지 않습니다",
  "no repository": "레포지토리가 없습니다",
  "this run has no code": "이 실행에는 코드가 없습니다",
  "`{}` means every repository. Choose another name": "`{}`는 모든 레포지토리를 뜻합니다. 다른 이름을 쓰세요",
  "another program is changing this repository. Try again in a moment":
    "다른 프로그램이 이 레포지토리를 바꾸는 중입니다. 잠시 뒤 다시 하세요",
  "git is not installed": "Git이 설치되어 있지 않습니다",
  "git {}: {}": "git {} 명령이 실패했습니다: {}",
  "the branch `{}` is open in another folder. Switch that folder to another branch first":
    "`{}` 브랜치가 다른 폴더에 열려 있습니다. 그 폴더를 먼저 다른 브랜치로 바꾸세요",
  "the work of this run is gone from the repository. Start it over, or as new work":
    "이 실행에서 한 일이 레포지토리에 없습니다. 처음부터 다시 하거나 새 업무로 시작하세요",
  "`{}` is not a name for a branch": "`{}`는 브랜치 이름으로 쓸 수 없습니다",

  // Connections and secrets.
  "the address has to start with https://": "주소는 https://로 시작해야 합니다",
  "the address has to start with http:// or https://": "주소는 http://나 https://로 시작해야 합니다",
  "a value in this address leads out of the path that was agreed to": "주소에 채운 값이 동의한 경로 밖으로 나갑니다",
  "this is not a usable address": "쓸 수 없는 주소입니다",
  "the short name uses a-z, 0-9, - and _, and is not `{}`":
    "짧은 이름에는 영문 소문자, 숫자, -, _만 쓸 수 있고 `{}`는 안 됩니다",
  "there is no such connection for this provider": "이 제공자에는 그런 연결이 없습니다",
  "there is no connection called `{}`": "`{}` 연결이 없습니다",
  "the connection `{}` has no key": "`{}` 연결에 키가 없습니다",
  "the connection `{}` is for the other provider": "`{}` 연결은 다른 제공자용입니다",
  "connection `{}` is for the other provider": "`{}` 연결은 다른 제공자용입니다",
  "secret `{}` is not saved": "`{}` 비밀값이 저장되어 있지 않습니다",
  "a secret needs a short name": "비밀값에는 짧은 이름이 필요합니다",
  "a name with a slash is for the secrets of an extension, and there is none called `{}`":
    "빗금이 든 이름은 확장의 비밀값에만 씁니다. `{}` 확장이 없습니다",
  "a secret only goes to a place that is written out, not to one that comes from a value":
    "비밀값은 직접 적어 둔 주소로만 보냅니다. 값으로 만든 주소로는 보내지 않습니다",
  "the name of a secret has to be written out, not made from a value":
    "비밀값의 이름은 직접 적어야 합니다. 값으로 만들 수 없습니다",
  "`{}` is the key of a model connection. It goes to the model and nowhere else":
    "`{}`는 모델 연결의 키입니다. 모델 말고는 어디에도 보내지 않습니다",
  "`{}` belongs to the extension `{}`": "`{}`는 `{}` 확장만 쓸 수 있는 비밀값입니다",
  "this pipeline sends a secret somewhere new. Look at it before you deploy":
    "이 파이프라인은 비밀값을 새로운 곳에 보냅니다. 배포하기 전에 확인하세요",
  "this pipeline sends a secret somewhere new. Look at it before you run it":
    "이 파이프라인은 비밀값을 새로운 곳에 보냅니다. 돌리기 전에 확인하세요",

  // What stops an agent.
  "sign-in needed: {}": "로그인이 필요합니다: {}",
  "this model cannot be used: {}": "이 모델을 쓸 수 없습니다: {}",
  "the usage limit was reached: {}": "사용 한도를 다 썼습니다: {}",
  "the earlier conversation is no longer available": "앞선 대화를 더 이상 이어 갈 수 없습니다",
  "this is too long for the model: {}": "모델이 읽기에 너무 깁니다: {}",
  "the cost limit was reached": "비용 한도에 닿았습니다",
  stopped: "멈췄습니다",
  "the time limit was reached": "시간 한도에 닿았습니다",
  "the cost limit of this step was reached": "이 스텝의 비용 한도에 닿았습니다",
  "this run has used ${} of ${}": "이 실행이 쓴 비용이 한도에 닿았습니다: ${} / ${}",
  "connection {} has used ${} of its ${} for this month": "{} 연결이 이번 달 한도에 닿았습니다: ${} / ${}",
  "did not get through its harness in {} tries:\n{}": "{}번 고쳤지만 하네스를 통과하지 못했습니다:\n{}",
  "These files may not be changed here. The changes were undone: {}": "여기서 바꾸면 안 되는 파일이라 되돌렸습니다: {}",
  "Existing tests may not be deleted. Bring back: {}": "있던 테스트는 지울 수 없습니다. 되살려야 할 것: {}",
  "{} files changed. Make the change smaller.": "파일 {}개가 바뀌었습니다. 변경을 줄여야 합니다.",
  "{} lines changed. Make the change smaller.": "{}줄이 바뀌었습니다. 변경을 줄여야 합니다.",
  "Resolve the marks of the conflict in: {}": "충돌 표시를 풀어야 할 파일: {}",
  "Remove these from the change: {}": "변경에서 빼야 할 것: {}",
  "`{}` is empty. This agent always has to fill it in.":
    "`{}` 항목이 비었습니다. 이 에이전트가 늘 채워야 하는 것입니다.",
  "`{}` did not finish within 15 minutes\n{}": "`{}` 명령이 15분 안에 끝나지 않았습니다\n{}",
  "The marks of a conflict are still in: {}": "충돌 표시가 남아 있는 파일: {}",
  "a code step needs a repository": "코드를 바꾸는 스텝에는 레포지토리가 필요합니다",
  "context addresses have to start with https://": "컨텍스트 주소는 https://로 시작해야 합니다",
  "context file `{}` is in neither the settings folder nor the repository's base branch":
    "컨텍스트 파일 `{}`가 설정 폴더에도, 레포지토리의 기준 브랜치에도 없습니다",
  "could not read {}": "{} 주소를 읽지 못했습니다",

  "the agent finished without the requested result": "에이전트가 결과를 내지 않고 끝났습니다",
  "ended with code {} and gave no result": "결과 없이 코드 {}로 끝났습니다",
  "the runner gave no `result`": "실행기가 `result`를 주지 않았습니다",
  "runner `{}` is not installed": "`{}` 실행기가 설치되어 있지 않습니다",
  "the demo has no answer for `{}`": "시연에 `{}`의 답이 준비되어 있지 않습니다",
  "The lines of these files cannot be counted: {}": "몇 줄 바뀌었는지 셀 수 없는 파일: {}",

  // What stops a step.
  "This step was cut off while it was changing something outside. Check whether it went through.":
    "밖의 것을 바꾸던 중에 끊겼습니다. 실제로 됐는지 확인해 주세요.",
  "`{}` did not finish in time\n\n```\n{}\n```": "`{}` 명령이 시간 안에 끝나지 않았습니다\n\n```\n{}\n```",
  "`{}` ended with code {}\n\n```\n{}\n```": "`{}` 명령이 코드 {}로 끝났습니다\n\n```\n{}\n```",
  "{} {} answered {}\n\n{}": "{} {} 요청에 {} 응답이 왔습니다\n\n{}",
  "`save_as: {}` is a protected path": "`save_as: {}`는 보호 경로입니다",
  "`save_as: {}` leaves the repository": "`save_as: {}`는 레포지토리 밖입니다",
  "`back_to` names a missing step": "`back_to`에 적은 스텝이 없습니다",
  "extension `{}` no longer has `{}`": "`{}` 확장에 `{}`가 더 이상 없습니다",
  "this extension is not in the deployed version": "배포된 버전에 없는 확장입니다",
  "a step went missing": "스텝 하나가 사라졌습니다",
  "a deployment is gone": "배포된 버전이 사라졌습니다",
  "bad step": "스텝이 잘못됐습니다",
  "bad trigger": "시작 조건이 잘못됐습니다",
  "bad `for`": "`for` 값이 잘못됐습니다",
  "internal error: {}": "Weir 안에서 오류가 났습니다: {}",
  "`{}` is not installed or not on PATH": "`{}`가 설치되어 있지 않거나 PATH에 없습니다",
  "could not start `{}`": "`{}`를 시작하지 못했습니다",
  "nothing to run": "실행할 것이 없습니다",
  "this data was written by a newer version of Weir. Update the app to open it":
    "더 새로운 Weir가 쓴 기록입니다. 앱을 올려야 열 수 있습니다",
  "the sandbox has no way to name the folder {}": "샌드박스 규칙에 적을 수 없는 폴더 이름입니다: {}",
  "the sandbox has no way to name the checkout": "샌드박스 규칙에 적을 수 없는 작업 폴더 이름입니다",

  // Names, files and versions.
  "`{}` is not a usable name: use a-z, 0-9, - and _": "`{}`는 쓸 수 없는 이름입니다. 영문 소문자, 숫자, -, _만 됩니다",
  "`{}` is not a usable id: use a-z, 0-9, - and _": "`{}`는 쓸 수 없는 id입니다. 영문 소문자, 숫자, -, _만 됩니다",
  "there is already a pipeline called `{}`": "`{}` 파이프라인이 이미 있습니다",
  "{} already exists": "{}가 이미 있습니다",
  "no such template": "그런 템플릿이 없습니다",
  "a team standard cannot extend another one": "팀 표준은 다른 표준을 이어받을 수 없습니다",
  "that file is too large": "파일이 너무 큽니다",
  "this is not a text file": "텍스트 파일이 아닙니다",
  "this pipeline has mistakes. Fix them before exporting": "고칠 곳이 있습니다. 고친 뒤 내보내세요",
  "a file in the bundle is not text": "묶음에 텍스트가 아닌 파일이 있습니다",
  "the bundle is larger than 5 MB": "묶음이 5MB보다 큽니다",
  "there is no pipeline.yml in the bundle": "묶음에 pipeline.yml이 없습니다",
  "unexpected file in the bundle: {}": "묶음에 있으면 안 되는 파일입니다: {}",
  "too many files": "파일이 너무 많습니다",
  "that path leaves the folder": "폴더 밖으로 나가는 경로입니다",
  "no folder": "폴더가 없습니다",
  "rule documents are rules/<name>.md": "규칙 문서는 rules/<이름>.md에 둡니다",
  "empty pipeline": "빈 파이프라인입니다",
  "agent without a version": "버전이 없는 에이전트입니다",
  "agent {}: {}": "에이전트 {}: {}",
  "agent `{}` is missing from the deployed version": "배포된 버전에 `{}` 에이전트가 없습니다",
  "agent `{}@{}` does not exist": "`{}@{}` 에이전트가 없습니다",
  "team standard `{}@{}` does not exist": "`{}@{}` 팀 표준이 없습니다",

  // Extensions.
  "not installed": "설치되어 있지 않습니다",
  "no such part": "그런 부분이 없습니다",
  "which part?": "어느 부분인지 골라 주세요",
  "extension {} {} is not installed": "{} {} 확장이 설치되어 있지 않습니다",
  "extension `{}` is still being developed. Install it before deploying, or use a test run":
    "`{}` 확장은 아직 개발 중입니다. 설치한 뒤 배포하거나 시험 실행으로 돌리세요",
  "extension `{}` is no longer being developed here": "`{}` 확장은 이제 여기서 개발하지 않습니다",
  "{} {} is already installed with different content. Raise `version` in extension.yml":
    "{} {}가 다른 내용으로 이미 설치되어 있습니다. extension.yml의 `version`을 올리세요",
  "an extension can be 200 MB at most": "확장은 200MB까지 됩니다",
  "the language is js, python or shell": "언어는 js, python, shell 중 하나입니다",
  "`{}` has no trigger `{}`": "`{}`에 `{}` 트리거가 없습니다",
  "no answer within {} seconds{}": "{}초 안에 답이 없었습니다{}",
  "the extension ended with code {} and gave no result{}": "확장이 결과 없이 코드 {}로 끝났습니다{}",
  "not JSON: {}": "JSON이 아닙니다: {}",
  "a runner answers with `result: { result: {} }`": "실행기는 `result: { result: {} }` 모양으로 답해야 합니다",
  "expected {} events, got {}": "이벤트 {}개를 기대했는데 {}개가 왔습니다",
  "{}: expected {}, got {}": "{}: {}를 기대했는데 {}가 왔습니다",
  "keeps running after cancel": "취소한 뒤에도 계속 돕니다",
  "the same input gave different event ids, so one event could start two runs":
    "같은 입력인데 이벤트 id가 다릅니다. 이벤트 하나로 실행이 두 번 시작될 수 있습니다",

  // Checking a pipeline.
  "`version` has to be 1": "`version`은 1이어야 합니다",
  "give the pipeline a `name`": "파이프라인에 `name`을 적으세요",
  "add at least one step": "스텝을 하나 이상 넣으세요",
  "two steps are called `{}`": "`{}` 스텝이 두 개입니다",
  "say what this step does with `use:`": "`use:`에 이 스텝이 할 일을 적으세요",
  "`{}` does not exist. Built-in steps: {}": "`{}`는 없습니다. 기본 스텝: {}",
  "`{}` does not exist. Built-in triggers: {}": "`{}`는 없습니다. 기본 시작 조건: {}",
  "put at least one agent in this step": "이 스텝에 에이전트를 하나 이상 넣으세요",
  "there is no agent called `{}`": "`{}` 에이전트가 없습니다",
  "pin a version: `{}@{}`": "버전을 정하세요: `{}@{}`",
  "pin the version: `{}@{}`": "버전을 정하세요: `{}@{}`",
  "agent `{}` has no version {}": "`{}` 에이전트에 버전 {}이 없습니다",
  "two agents cannot change the same code at once. Use `run: sequence`":
    "에이전트 둘이 같은 코드를 동시에 바꿀 수 없습니다. `run: sequence`를 쓰세요",
  "only `core/agent` steps have agents": "에이전트는 `core/agent` 스텝에만 둘 수 있습니다",
  "`with.run` is the command to run": "`with.run`에 실행할 명령을 적으세요",
  "`with.url` is the address to call": "`with.url`에 부를 주소를 적으세요",
  "`with.question` is what to ask": "`with.question`에 물어볼 것을 적으세요",
  "`with.for` is how long to wait, such as `30m`": "`with.for`에 기다릴 시간을 적으세요. 예: `30m`",
  "`with.for` looks like `45s`, `30m`, `2h` or `1d`": "`with.for`는 `45s`, `30m`, `2h`, `1d`처럼 적습니다",
  "`{}` cannot go into a command line. Pass it through `with.env` and read it as a variable":
    "`{}`는 명령줄에 바로 넣을 수 없습니다. `with.env`로 넘기고 변수로 읽으세요",
  "`show` names `{}`, which is not an earlier step": "`show`의 `{}`는 앞선 스텝이 아닙니다",
  "`chat_with: {}` has to be an earlier agent step": "`chat_with: {}`는 앞선 에이전트 스텝이어야 합니다",
  "`due` looks like `4h` or `1d`": "`due`는 `4h`나 `1d`처럼 적습니다",
  "`back_to: {}` has to be this step or an earlier one": "`back_to: {}`는 이 스텝이나 앞선 스텝이어야 합니다",
  "`max` can be 10 at most": "`max`는 10까지 됩니다",
  "`with.cron` is the schedule, such as `0 9 * * 1-5`": "`with.cron`에 일정을 적으세요. 예: `0 9 * * 1-5`",
  "`{}` is not a schedule: {}": "`{}`는 일정이 아닙니다: {}",
  "input `{}` can only read `event`": "`{}` 입력은 `event`만 읽을 수 있습니다",
  "`on: {}` is not waiting, failed or done": "`on: {}`에는 waiting, failed, done만 됩니다",
  "`steps.{}` is not an earlier step": "`steps.{}`는 앞선 스텝이 아닙니다",
  "write `steps.<id>.output`": "`steps.<id>.output`처럼 적으세요",
  "`{}` is unknown. Use steps, change, inputs, event, run or repository":
    "`{}`는 모르는 값입니다. steps, change, inputs, event, run, repository를 쓸 수 있습니다",
  "extension `{}` is not installed": "`{}` 확장이 설치되어 있지 않습니다",
  "`{}` is a {}, not a {}": "`{}`는 {}입니다. {} 자리에는 쓸 수 없습니다",
  "`{}` is installed as version {}, not {}": "`{}`는 버전 {}으로 설치되어 있습니다. 적힌 버전은 {}입니다",
  "`with.{}` is needed{}": "`with.{}` 값이 필요합니다{}",
  "`{}` has no setting called `{}`": "`{}`에 `{}` 설정이 없습니다",
  "`with.{}` should be {}": "`with.{}` 값은 {}이어야 합니다",
  "`with.{}` has to be one of {}": "`with.{}` 값은 다음 중 하나입니다: {}",
  "the marks of `${{` are not closed": "`${{`가 닫히지 않았습니다",
  "`with.url`: {}": "`with.url`: {}",

  // What a team standard holds on to.
  "`{}` is locked by the team standard: {}": "`{}`는 팀 표준이 잠근 스텝입니다: {}",
  "it cannot be moved": "옮길 수 없습니다",
  "its kind cannot change": "종류를 바꿀 수 없습니다",
  "`when` cannot be added or changed": "`when`을 더하거나 바꿀 수 없습니다",
  "it cannot be switched to observe": "지켜보기로 바꿀 수 없습니다",
  "every reviewer has to pass": "모든 리뷰어가 통과시켜야 합니다",
  "`on_fail` cannot change": "`on_fail`을 바꿀 수 없습니다",
  "it cannot need fewer approvals": "승인 수를 줄일 수 없습니다",
  "everything it shows has to stay": "보여 주는 것을 뺄 수 없습니다",
  "its settings cannot change": "설정을 바꿀 수 없습니다",
  "agents can be added but not removed": "에이전트는 더할 수만 있고 뺄 수 없습니다",
  "`after: {}` names a step that does not exist": "`after: {}`에 적은 스텝이 없습니다",
  "say where this step goes with `after: <step id>`": "`after: <스텝 id>`로 어디에 넣을지 적으세요",

  // Checking an agent.
  "give the agent a `name`": "에이전트에 `name`을 적으세요",
  "`runner` is one of {} or an installed runner extension": "`runner`는 {} 또는 설치한 실행기 확장입니다",
  "Claude Code cannot run `{}`": "Claude Code로는 `{}` 모델을 쓸 수 없습니다",
  "Codex cannot run `{}`": "Codex로는 `{}` 모델을 쓸 수 없습니다",
  "`effort` is one of {}": "`effort`는 다음 중 하나입니다: {}",
  "`connection` is for Claude Code and Codex. A runner extension has secrets of its own":
    "`connection`은 Claude Code와 Codex에만 씁니다. 실행기 확장은 자기 비밀값을 씁니다",
  "MCP name `{}` uses a-z, 0-9, - and _": "MCP 이름 `{}`에는 영문 소문자, 숫자, -, _만 쓸 수 있습니다",
  "MCP `{}` needs either `command` or `url`": "MCP `{}`에는 `command`나 `url` 중 하나가 필요합니다",
  "a harness check needs a command in `run`": "하네스 검사의 `run`에 명령을 적으세요",
  "harness commands can only read `repository`, not `{}`": "하네스 명령은 `repository`만 읽을 수 있고 `{}`는 안 됩니다",
  "harness `max_rounds` can be 10 at most": "하네스의 `max_rounds`는 10까지 됩니다",
  "`{}` is not a valid path pattern": "`{}`는 쓸 수 없는 경로 모양입니다",
  "harness `require: {}` is not one of {}": "하네스의 `require: {}`는 다음 중 하나여야 합니다: {}",
  "with `network: true` this agent's shell can reach the internet and the sign-ins saved on this computer":
    "`network: true`이면 이 에이전트가 부른 명령이 인터넷과 이 컴퓨터에 저장된 로그인에 닿을 수 있습니다",
  "MCP `{}`: {}": "MCP `{}`: {}",
  "with `network: true` this agent's shell can read every file that you can read, and reach the internet":
    "`network: true`이면 이 에이전트가 부른 명령이 여러분이 읽을 수 있는 모든 파일을 읽고 인터넷에 보낼 수 있습니다",

  // Checking an extension.
  "`api: {}` is not supported by this version of Weir. It speaks api 1":
    "이 Weir는 `api: {}`를 모릅니다. api 1을 씁니다",
  "`name` uses a-z, 0-9, - and _": "`name`에는 영문 소문자, 숫자, -, _만 쓸 수 있습니다",
  "`{}` is a name that Weir uses itself. Choose another one": "`{}`는 Weir가 쓰는 이름입니다. 다른 이름을 고르세요",
  "`version` looks like 1.2.0": "`version`은 1.2.0처럼 적습니다",
  "`run` is the command that starts the extension": "`run`에 확장을 시작하는 명령을 적으세요",
  "add a trigger, step, runner or notifier": "트리거, 스텝, 실행기, 알림 중 하나를 넣으세요",
  "two entries are called `{}`": "`{}` 항목이 두 개입니다",
  "{} id `{}` uses a-z, 0-9, - and _": "{} id `{}`에는 영문 소문자, 숫자, -, _만 쓸 수 있습니다",
  "`{}.{}` has the unknown type `{}`": "`{}.{}`의 종류 `{}`를 모릅니다",
  "`every: {}` looks like `5m`": "`every: {}`는 `5m`처럼 적습니다",
  "trigger `{}` needs `mode: poll`. This version of Weir asks for news and cannot be called from outside":
    "`{}` 트리거에는 `mode: poll`이 필요합니다. 이 Weir는 밖에서 부를 수 없고 직접 물어봅니다",

  "extension.yml: {}": "extension.yml: {}",
  "`permissions.secrets` has `{}`. An extension has secrets of its own, so write the name alone":
    "`permissions.secrets`의 `{}`에는 이름만 적으세요. 확장은 자기 비밀값만 받습니다",

  "`provides: {}` is no interface of this version of Weir. It has `host`":
    "`provides: {}`는 이 Weir에 없는 인터페이스입니다. `host`가 있습니다",
  "`settings.{}` has the unknown type `{}`": "`settings.{}`의 종류 `{}`를 모릅니다",
  "`settings.{}` is a secret, so `permissions.secrets` has to list it too":
    "`settings.{}`는 비밀값이니 `permissions.secrets`에도 이름을 적으세요",
  "`{}.{}` cannot be required in a host. Make it a setting of the extension":
    "코드 저장소에서 `{}.{}`는 필수일 수 없습니다. 확장의 공통 설정으로 옮기세요",
  "`{}.{}` of a host is a {}": "코드 저장소의 `{}.{}`는 {}입니다",
  "`{}.{}` of a host takes at least the values of the interface":
    "코드 저장소의 `{}.{}`는 인터페이스에 있는 값을 모두 받아야 합니다",
  "`{}` of a host gives back `{}`": "코드 저장소의 `{}`는 `{}`를 돌려줘야 합니다",
  "`{}` of a host has `changes_outside: {}`": "코드 저장소의 `{}`는 `changes_outside: {}`여야 합니다",
  "`{}` of a host needs the setting `{}`": "코드 저장소의 `{}`에는 `{}` 설정이 필요합니다",
  "a host needs the step `{}`": "코드 저장소에는 `{}` 스텝이 필요합니다",
  "add an example input at fixtures/{}.<name>.json": "fixtures/{}.<이름>.json에 예시 입력을 넣으세요",
  "expected an error with `{}`, and there was none": "`{}` 오류가 나야 하는데 나지 않았습니다",
  "expected to wait with `{}`": "`{}`로 기다려야 하는데 기다리지 않았습니다",
  "it waits: {}": "기다리고 있습니다: {}",
  "this kind starts out in js or python": "이 종류는 js나 python으로 시작합니다",
  "the kind is one of {}": "종류는 {} 중 하나입니다",
  "fill in `{}` in the settings of the extension `{}` first":
    "먼저 `{}` 값을 채우세요. `{}` 확장의 공통 설정에 있습니다",
  "this pipeline was deployed without the extension `{}`. Deploy it again":
    "배포할 때 `{}` 확장이 없었습니다. 파이프라인을 다시 배포하세요",
  "this repository is at no code host that is known. Choose one in its settings":
    "이 레포지토리의 코드 저장소를 알 수 없습니다. 레포지토리 화면에서 고르세요",
  "repository `{}` is at no code host that is known. Choose one in its settings":
    "`{}` 레포지토리의 코드 저장소를 알 수 없습니다. 레포지토리 화면에서 고르세요",
  "what is sent to {} can be read on the way. Use https://, or say that this is all right":
    "{}로 보내는 내용은 중간에서 읽힐 수 있습니다. https:// 주소를 쓰거나, 괜찮다고 표시하세요",

  "the sandbox has no way to name the folder for passing things": "샌드박스가 임시 폴더의 이름을 다룰 수 없습니다",
  "`{}` only works on one code host. `{}` works wherever the repository is":
    "`{}`는 한 코드 저장소에서만 됩니다. `{}`로 쓰면 레포지토리가 어디에 있든 됩니다",

  "write the whole path of the folder, or one that begins with `~/`": "폴더의 전체 경로를 적거나 `~/`로 시작하세요",
  "choose a folder for the checkouts alone. Everything in it is closed to other runs":
    "작업 폴더로만 쓸 곳을 고르세요. 그 안의 것은 다른 실행이 볼 수 없게 닫힙니다",
  "this folder is in a Git repository. Choose one outside of it":
    "Git 레포지토리 안의 폴더입니다. 그 밖의 폴더를 고르세요",
  "nothing can be written to {}": "{}에 쓸 수 없습니다",
  "`{}` is no name for a variable. It has letters, digits and _":
    "`{}`는 변수 이름이 될 수 없습니다. 영문, 숫자, _만 씁니다",
  "`{}` is set by Weir itself. Choose another name": "`{}`는 Weir가 정하는 변수입니다. 다른 이름을 쓰세요",
  "`{}` is in `with.env` and in `with.secrets`": "`{}`가 `with.env`와 `with.secrets`에 둘 다 있습니다",
  "`with.secrets` has a name and the name of a saved secret on each line":
    "`with.secrets`에는 한 줄에 이름 하나와 저장한 비밀값의 이름을 적습니다",
  "The sandbox keeps `{}` closed. If this needs it, open it in the settings of the repository.":
    "샌드박스가 `{}`를 닫아 두었습니다. 꼭 필요하면 레포지토리 화면에서 열어 주세요.",

  "`{}` has sign-ins or keys in it, so it stays closed. Save the one value a step needs as a secret":
    "`{}`에는 로그인 정보나 키가 있어 열 수 없습니다. 스텝에 필요한 값 하나만 비밀값으로 저장해 넣으세요",
  "`{}.{}` does not exist. There is {}": "`{}.{}`은(는) 없습니다. 쓸 수 있는 것: {}",
  "nothing says that it gives `{}`. Without a value this step is left out":
    "`{}` 값을 준다고 밝힌 곳이 없습니다. 값이 없으면 이 스텝을 건너뜁니다",
  "repository `{}` has no `{}` command, so this step is left out there":
    "`{}` 레포지토리에 `{}` 명령이 없어 이 스텝을 건너뜁니다",
  "only {} MB are free where the checkouts are made. Make room, then try this again":
    "작업 폴더가 있는 디스크에 {}MB만 남았습니다. 공간을 비운 뒤 다시 하세요",
  "A package registry has refused this command, which says nothing about the code. The sandbox keeps `{}` closed. If the password is in there, a person can give it to this step as a secret, or open that file in the settings of the repository.":
    "패키지 저장소가 이 명령을 거절했습니다. 코드 문제가 아닙니다. 샌드박스가 `{}`를 닫아 두었습니다. 비밀번호가 거기에 있다면 이 스텝에 비밀값으로 주거나, 레포지토리 화면에서 그 파일을 열어 주세요.",
  "`{}` is no repository": "`{}` 레포지토리가 없습니다",
  "`every: {}` has to be `10s` or more": "`every: {}`는 `10s` 이상이어야 합니다",

  // Expressions.
  "`${{` without a closing `}}`": "`${{`가 `}}`로 닫히지 않았습니다",
  "`{}` has something left over at the end": "`{}` 끝에 남는 것이 있습니다",
  "bad number": "숫자가 잘못됐습니다",
  "contains() takes two values": "contains()에는 값이 두 개 필요합니다",
  "expected a value, found {}": "값이 와야 할 자리에 {}가 있습니다",
  "expression is nested too deeply": "식이 너무 깊게 겹쳤습니다",
  "missing `)`": "`)`가 빠졌습니다",
  "unclosed string in `{}`": "`{}`에 닫히지 않은 따옴표가 있습니다",
  "unexpected `{}` in `{}`": "`{}`는 올 수 없는 글자입니다: `{}`",
  "unknown function `{}`; only contains(a, b) exists": "`{}` 함수는 없습니다. contains(a, b)만 있습니다",

  "the settings of the extension `{}`: {}": "`{}` 확장의 공통 설정: {}",

  // The extensions that come with the app, and the kit that is in each of them.
  "the pull request was merged with commits that were not approved here":
    "여기서 승인하지 않은 커밋이 섞인 채로 PR이 병합됐습니다",
  "the merge request was merged with commits that were not approved here":
    "여기서 승인하지 않은 커밋이 섞인 채로 MR이 병합됐습니다",
  "a host needs a method called {}": "코드 저장소에는 {} 메서드가 필요합니다",
  "the pipeline was cancelled on GitLab: {}": "GitLab에서 파이프라인이 취소됐습니다: {}",
  "GitLab refuses to merge it: {}": "GitLab이 병합을 거절했습니다: {}",
  "No pipeline has started for this commit yet": "이 커밋의 파이프라인이 아직 시작되지 않았습니다",
  "A workflow has more jobs to start": "아직 시작하지 않은 워크플로 작업이 있습니다",
  "GITLAB_TOKEN may not do this. It needs the scope `api` and the role Developer or higher":
    "GITLAB_TOKEN에 권한이 없습니다. `api` 범위와 Developer 이상의 역할이 필요합니다",
  "GITLAB_TOKEN may not merge into {}": "GITLAB_TOKEN에 {} 브랜치로 병합할 권한이 없습니다",
  "GitHub is holding the merge: ": "GitHub가 병합을 막고 있습니다: ",
  "GitHub is holding the merge: {}": "GitHub가 병합을 막고 있습니다: {}",
  "GitHub needs a sign-in. Run `gh auth login` in a terminal":
    "GitHub 로그인이 필요합니다. 터미널에서 `gh auth login`을 실행하세요",
  "GitLab does not accept GITLAB_TOKEN. It may have run out":
    "GitLab이 GITLAB_TOKEN을 받지 않습니다. 만료됐을 수 있습니다",
  "GitLab does not merge it yet": "GitLab이 아직 병합하지 않습니다",
  "GitLab is checking whether it can be merged": "GitLab이 병합할 수 있는지 확인하고 있습니다",
  "GitHub did not run {}. Run it again there: {}": "GitHub가 {} 검사를 돌리지 못했습니다. 거기서 다시 실행하세요: {}",
  "Somebody stopped the pipeline. Run it again on GitLab: {}":
    "누군가 파이프라인을 멈췄습니다. GitLab에서 다시 실행하세요: {}",
  "GitLab could not run {}. Run it again there: {}": "GitLab이 {} 작업을 돌리지 못했습니다. 거기서 다시 실행하세요: {}",
  "GitLab is holding the merge: {}": "GitLab이 병합을 막고 있습니다: {}",
  "GitLab is merging it": "GitLab이 병합하고 있습니다",
  "GitLab is still taking in the new commit": "GitLab이 새 커밋을 받아들이고 있습니다",
  "GitLab wants a pipeline that has passed": "GitLab 파이프라인이 통과해야 병합할 수 있습니다",
  "Giving the checks time to start": "검사가 시작되기를 기다립니다",
  "Giving the pipeline time to start": "파이프라인이 시작되기를 기다립니다",
  "No checks have started yet": "아직 시작한 검사가 없습니다",
  "No pipeline has started yet": "아직 시작한 파이프라인이 없습니다",
  "Somebody has to start a job on GitLab: {}": "GitLab에서 사람이 시작해야 하는 작업이 있습니다: {}",
  "The pipeline is {}": "파이프라인 상태: {}",
  "These checks failed:\n{}": "통과하지 못한 검사:\n{}",
  "These jobs failed:\n{}": "통과하지 못한 작업:\n{}",
  "Waiting for a review on GitHub": "GitHub에서 리뷰를 기다립니다",
  "Waiting for an approval on GitLab": "GitLab에서 승인을 기다립니다",
  "Waiting for the open threads on GitLab": "GitLab에서 끝나지 않은 대화를 기다립니다",
  "a reviewer asked for changes on GitHub": "GitHub에서 리뷰어가 수정을 요청했습니다",
  "a reviewer asked for changes on GitLab": "GitLab에서 리뷰어가 수정을 요청했습니다",
  "an address has no name and no password in it": "주소에는 이름이나 비밀번호를 넣을 수 없습니다",
  "an event needs an id that is the same every time": "이벤트에는 늘 같은 id가 있어야 합니다",
  "git cannot sign in to the server of this repository. Try `git push` in it from a terminal once":
    "git이 이 레포지토리의 서버에 로그인하지 못했습니다. 터미널에서 `git push`를 한 번 해 보세요",
  "save GITLAB_TOKEN for the extension GitLab first": "먼저 GitLab 확장에 GITLAB_TOKEN을 저장하세요",
  "the GitLab at {} has no project {}, or GITLAB_TOKEN may not see it":
    "{}의 GitLab에 {} 프로젝트가 없거나, GITLAB_TOKEN으로 볼 수 없습니다",
  "the `origin` of this repository is no address on a server": "이 레포지토리의 `origin`이 서버 주소가 아닙니다",
  "the address of {} has to start with https://": "{} 주소는 https://로 시작해야 합니다",
  "What {} needs is merged. Its own checks have not passed yet. Run them again there once they can see it":
    "{}에 필요한 변경은 병합됐습니다. 그런데 이쪽 검사가 아직 통과하지 못했습니다. 새 버전을 쓸 수 있게 되면 거기서 검사를 다시 돌려 주세요",
  "there is a link where the checkout {} was, so nothing is done in it":
    "작업 폴더 {}가 있던 자리에 링크가 있어서 아무것도 하지 않았습니다",
  "this step goes from one repository to the next, so try it again. It does nothing twice":
    "레포지토리마다 차례로 하는 스텝이라 다시 해야 합니다. 이미 끝난 것은 두 번 하지 않습니다",
  "the repository is gone": "레포지토리를 찾을 수 없습니다",
  "no such file in this run": "이 실행에 그런 파일이 없습니다",
  "a commit of this run is not known": "이 실행의 커밋을 알 수 없습니다",
  "`{}` is at a code host and `{}` is at none, so they cannot go together. Choose one in the settings of `{}`":
    "`{}`는 코드 저장소에 있고 `{}`는 없어서 같이 고칠 수 없습니다. `{}`의 설정에서 코드 저장소를 고르세요",
  "`{}` and `{}` are the same repository": "`{}`와 `{}`는 같은 레포지토리입니다",
  "the folders of `{}` and `{}` have the same name, so they cannot lie side by side":
    "`{}`와 `{}`의 폴더 이름이 같아서 나란히 둘 수 없습니다",
  "the folder of `{}` has a name that cannot be used here. Rename it first":
    "`{}`의 폴더 이름은 여기서 쓸 수 없습니다. 먼저 이름을 바꾸세요",
  "this pipeline has no repository, so none can go along with it":
    "이 파이프라인에는 레포지토리가 없어서 다른 레포지토리를 같이 고칠 수 없습니다",
  "with these repositories, `{}` goes to {} as well. Look at it before you start":
    "이 레포지토리들과 함께 하면 `{}` 값이 {}에도 갑니다. 시작하기 전에 확인하세요",
  'the example has no answer for "{} {}{}"': '예시에 "{} {}{}"의 응답이 없습니다',
  'the example has no answer for "{}"': '예시에 "{}"의 응답이 없습니다',
  "the merge request conflicts with {}. Doing the step that writes the code again brings it in":
    "MR이 {} 브랜치와 충돌합니다. 코드를 쓰는 스텝을 다시 하면 합쳐집니다",
  "the merge request has commits that were not approved here": "MR에 여기서 승인하지 않은 커밋이 있습니다",
  "the merge request was closed on GitLab": "GitLab에서 MR이 닫혔습니다",
  "the pull request conflicts with {}. Doing the step that writes the code again brings it in":
    "PR이 {} 브랜치와 충돌합니다. 코드를 쓰는 스텝을 다시 하면 합쳐집니다",
  "the pull request has commits that were not approved here": "PR에 여기서 승인하지 않은 커밋이 있습니다",
  "the pull request was closed on GitHub": "GitHub에서 PR이 닫혔습니다",
  "the way to merge is squash, merge or rebase": "병합 방식은 squash, merge, rebase 중 하나입니다",
  "there is no merge request for this branch yet": "이 브랜치의 MR이 아직 없습니다",
  "there is no merge request for this branch": "이 브랜치의 MR이 없습니다",
  "there is no pull request for this branch yet": "이 브랜치의 PR이 아직 없습니다",
  "there is no pull request for this branch": "이 브랜치의 PR이 없습니다",
  'this extension has no "{}"': '이 확장에는 "{}"이 없습니다',
  "this pipeline has no repository": "이 파이프라인에는 레포지토리가 없습니다",
  "this repository is at {}, and the GitLab in the settings is {}":
    "이 레포지토리는 {}에 있는데, 설정한 GitLab은 {}입니다",
  "{} answered {}: {}": "{}에서 {} 응답이 왔습니다: {}",
  "{} did not answer: {}": "{}에서 응답이 없습니다: {}",
  "{} has moved on, and this project only merges what is based on it. Doing the step that writes the code again brings it in":
    "{} 브랜치가 앞서 나갔고, 이 프로젝트는 최신 상태 위의 변경만 병합합니다. 코드를 쓰는 스텝을 다시 하면 합쳐집니다",
  "{} is not installed": "{}이 설치되어 있지 않습니다",
  "{} of {} checks are still running": "검사 {}개가 아직 돌고 있습니다 (모두 {}개)",
  "{} sent the question on to {}. Is the address right, and the token valid?":
    "{}에서 {}로 넘겨 보냈습니다. 주소와 토큰이 맞는지 확인하세요",
  "{}.{} needs a method called {}": "{}.{}에 {} 메서드가 필요합니다",
};
