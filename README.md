# PlantUML Studio

Rust + egui/eframe로 만든 **`.puml` 전용 텍스트·그래픽 UML 편집기**입니다.
AI가 생성한 PlantUML을 열거나 붙여넣고, 소스와 편집 가능한 도형을 함께 수정한 뒤 같은 `.puml` 파일로 저장합니다.
기존 객체 편집기는 Rust로 실행됩니다. 확장 문법은 Java 기반 공식 PlantUML 엔진이 로컬에서 처리합니다. 외부 렌더링 서버는 사용하지 않습니다.

![제목·스타일·노트를 적용한 소스와 그래픽 화면](docs/ui/puml-styled.png)

## 실행

Rust 1.88 이상과 플랫폼 개발 도구가 필요합니다.

```sh
# 공식 렌더링을 사용할 때 Java 17을 준비하고 한 번 실행합니다.
sh scripts/install-plantuml.sh
cargo run --release
cargo run --release -- example/sdv_vehicle_usecase.puml
cargo build --release
```

일상적인 편집에는 최적화된 `--release` 빌드를 권장합니다. 개발용 `cargo run`은 큰 다이어그램에서 느려질 수 있습니다. [성능 측정 결과](docs/performance.md).

macOS는 Xcode Command Line Tools, Linux는 OpenGL·X11/Wayland·xkbcommon 개발 라이브러리와 파일 대화상자용 XDG Desktop Portal이 필요합니다.

## 파일 하나로 작업하기

1. **열기**로 `.puml`을 선택하거나 창에 파일을 드롭합니다. **새 다이어그램**에서는 종류를 선택합니다.
2. AI 코드는 **코드 붙여넣기**로 시작하거나 왼쪽 **SOURCE** 편집기에 붙여넣습니다.
3. **검사**로 문법을 확인하고 **Apply** 또는 Cmd/Ctrl+Enter로 그래픽에 적용합니다.
4. 오른쪽 **CANVAS**에서 요소를 추가·이동·수정합니다. 요소를 선택하고 **속성**을 열면 이름·멤버·연결 대상을 수정할 수 있습니다.
5. **저장** 또는 Cmd/Ctrl+S로 같은 `.puml`에 저장합니다. 미적용 코드가 있으면 먼저 검사·적용하며, 실패하면 기존 파일과 정상 그래픽을 유지합니다.
6. **분할 / 코드 / 그래픽**으로 화면을 전환합니다. 파일마다 독립된 탭·소스·그래픽·실행 취소 이력을 갖습니다.

탭을 더블클릭하거나 **파일 → 파일 이름 변경**을 선택하세요. 확장자 없이 이름을 입력하면 같은 폴더에서 파일 이름만 변경됩니다. 새 문서에서는 첫 저장 시 사용할 이름을 지정합니다.

프로젝트 트리나 별도 Import/Export 절차 없이 기본 열기·저장이 모두 `.puml`입니다.
**다른 이름으로 저장**도 `.puml`을 사용합니다. PNG/SVG는 **이미지 내보내기**에서 만듭니다.
소스 복사는 현재 편집 중인 코드를 클립보드로 보냅니다.

### 동기화와 변경 보호

- 그래픽 의미가 바뀌면 미적용 코드가 없는 소스를 갱신합니다. 원래 주석·서식은 그래픽 수정 시 정규화될 수 있습니다.
- 소스에 미적용 변경이 있으면 그대로 유지합니다. 그래픽도 바뀌었을 때 Apply 또는 재생성을 확인합니다.
- **재생성**은 현재 그래픽을 기준으로 코드를 만듭니다. 미적용 코드는 확인 없이 덮어쓰지 않습니다. 생성이 실패해도 현재 코드를 지우지 않습니다.
- 구문 오류·미지원 문법은 행/열로 안내합니다. 파싱 실패로 정상 도형을 교체하지 않습니다.
- 저장 전 다른 프로그램의 수정/삭제를 확인하고 덮어쓰기를 거부합니다. 원자적 임시 쓰기와 협력 `.puml.lock` 잠금을 사용합니다.
- 변경된 파일을 닫거나 앱을 종료할 때 **저장하고 계속 / 변경 버리기 / 취소**를 선택합니다. 저장 실패 시 파일을 닫지 않습니다.
- 저장되지 않은 초안의 자동 복구는 현재 제공하지 않습니다. 코드와 배치 변경은 저장 버튼으로 기록하세요.

### 배치도 같은 `.puml` 안에

표준 PlantUML 코드가 다이어그램의 의미를 저장합니다. 도형의 수동 위치·크기, 연결선 경로·포트, 표시 옵션과 화면 배치는 파일 끝의 선택적 **PlantUML 줄 주석**에 기록합니다.
다른 PlantUML 도구는 주석을 무시하고 구조를 읽을 수 있으며 별도 데이터 파일은 만들지 않습니다.

```plantuml
@startuml
actor Driver
usecase "차량 운행" as Drive
Driver -- Drive
@enduml
' @uml-studio-layout { ... presentation data ... }
```

위 주석의 예시 내용은 설명용이며 실제 저장 시 유효한 데이터가 자동 생성됩니다.
소스 편집기에서는 배치 주석을 숨깁니다. 주석을 외부에서 제거해도 의미는 유지되며 다음 열기에서 자동 배치합니다.
배치는 Alias에 연결합니다. 외부에서 Alias를 바꾸면 해당 도형의 기존 배치는 적용되지 않을 수 있습니다.
손상된 주석이나 유효 범위를 벗어난 좌표는 오류로 안내합니다. 외부에서 다이어그램 종류를 바꾸면 이전 종류의 배치는 적용하지 않습니다.
설정 파일은 최근 `.puml` 목록과 테마만 저장하며, 도면 데이터를 담지 않습니다.

## 지원 문법

### 로컬 공식 엔진

열기, 검사, Apply, 저장, CLI는 객체 모델로 변환할 수 없는 문서에 공식 엔진을 사용합니다. 기존 문서도 SOURCE의 **공식 렌더링**으로 PlantUML의 배치와 스타일을 확인할 수 있습니다. **객체 편집으로 전환**은 원문을 내부 모델로 해석할 수 있을 때만 실행됩니다. 전환에 실패하면 마지막 렌더링과 원문을 유지합니다.

- 공식 모드에서 소스를 편집하고 Apply를 누릅니다. SVG에 원본 행 정보가 있는 요소는 클릭하면 소스 행이 선택됩니다. 직접 드래그·속성 변경은 객체 모드에서 가능합니다. 공식 모드의 확대·축소와 화면 맞춤은 편집 원문을 바꾸지 않습니다.
- 공식 전용 문서는 원문 그대로 저장합니다. 객체 모델이 표현할 수 없는 구조로 바꾸면 기존 수동 배치 주석을 새 파일에 쓰지 않습니다. 저장 후 다시 열면 문법을 기준으로 모드가 결정됩니다.
- [PlantUML CLI](https://plantuml.com/command-line) 1.2026.3의 SVG 출력을 화면과 PNG에 사용하며 SVG 내보내기는 엔진 출력을 저장합니다. 설치 스크립트는 Maven Central에서 JAR을 내려받아 SHA-256을 확인합니다. `cargo clean` 후에는 다시 설치하세요. 직접 설치한 JAR은 `PLANTUML_JAR`, Java 실행 파일은 `PLANTUML_JAVA`로 지정합니다. 기본 레이아웃은 Smetana이며 Graphviz를 사용하려면 `GRAPHVIZ_DOT`에 dot 경로를 설정합니다.
- [보안 프로필](https://plantuml.com/security) SANDBOX에서 실행합니다. 외부 파일·URL include는 제한됩니다. [전처리기](https://plantuml.com/preprocessing)의 인라인 변수와 프로시저는 지원합니다. Java 힙 384 MiB, 실행 25초, 소스 4 MiB, SVG 24 MiB, PNG 내보내기 한 변 8192px 및 총 16777216픽셀까지 허용합니다.
- 한 파일에 한 다이어그램, 한 페이지를 지원합니다. 공식 CLI가 제공하는 행 번호와 해당 행의 첫 코드 열을 표시합니다. 매크로로 생성된 행의 위치와 일부 글꼴·특수 SVG 효과는 다를 수 있습니다.
- 회귀 테스트는 [유스케이스](https://plantuml.com/use-case-diagram), [클래스](https://plantuml.com/class-diagram), [시퀀스](https://plantuml.com/sequence-diagram), [활동](https://plantuml.com/activity-diagram-beta), [상태](https://plantuml.com/state-diagram), [컴포넌트](https://plantuml.com/component-diagram), [배포](https://plantuml.com/deployment-diagram), [객체](https://plantuml.com/object-diagram), 패키지, [타이밍](https://plantuml.com/timing-diagram), 마인드맵, JSON과 전처리기 예제를 사용합니다. 설치 후 `cargo test --locked -- --include-ignored`로 실행합니다.

### 유스케이스 방향 우선 배치

단일 시스템 경계 또는 경계가 없는 유스케이스에서 방향 지정·숨김 연결을 사용하면 공식 엔진으로 문법을 확인한 뒤 **방향 우선 배치**를 기본으로 표시합니다. **공식 배치**를 선택하면 동일 원문에 대한 PlantUML 결과를 비교할 수 있습니다. 두 보기 모두 원문을 변경하지 않습니다. 화면에서 선택한 보기가 PNG·SVG 내보내기에 적용됩니다. CLI의 `--official`은 공식 배치를 선택합니다.

```plantuml
@startuml
left to right direction
actor Customer
rectangle Service {
    usecase Browse
    usecase Order
    Browse -[hidden]down- Order
}
actor Store
Customer -right- Browse
Customer -- Order
Order -right- Store
Order .up.> Browse : <<extend>>
@enduml
```

- `A -right- B`는 B를 A의 오른쪽에 놓습니다. `left`, `up`, `down`도 화면 좌표 기준이며 개별 제약이 전체 방향보다 우선합니다. 화살촉은 관계의 시작점과 끝점을 따릅니다.
- `[hidden]`은 정렬에만 사용합니다. 같은 종류·출발점·도착점·라벨의 include 또는 extend는 편집기에서 한 번만 그립니다. 선언 자체는 코드에 남습니다.
- 방향 우선 배치는 편집기의 도형과 글꼴을 사용합니다. `nodesep`, `ranksep`은 안전한 범위 내에서 간격에 반영합니다. 원본 스타일·마크업을 확인하려면 공식 배치를 사용하세요.
- 유스케이스 사이의 제약이 가로와 세로를 혼용하거나 순환할 때, 한 액터의 배치 조건이 충돌할 때, 중첩 경계·노트 등 별도 배치가 필요한 경우에는 공식 배치를 유지합니다. 방향 우선 보기는 최대 요소 256개와 표시 관계 512개를 대상으로 합니다.

### 객체 편집 문법

아래 문법은 내부 모델로 변환해 선택·이동·수정할 수 있습니다. 유스케이스 도구의 **자동 배치**는 수동 위치를 재배치합니다. 편집 중에는 부모 경계가 자식 도형을 포함하도록 확장됩니다.

공통: `@startuml` / `@startuml 문서이름` / `@enduml`, UTF-8·한글·BOM·LF/CRLF, 빈 줄,
`'`로 시작하는 줄 주석, `/' ... '/` 블록 주석, `"표시 이름" as Alias`, 전방 관계 참조,
이름의 `\n`과 따옴표 안 실제 줄바꿈, `\"`/`\\` 입력, `<U+XXXX>` 텍스트 이스케이프, `: 관계 이름`.
한 줄에 한 문장을 쓰고 `{`는 선언 줄 끝, `}`는 별도 줄에 씁니다.
Alias는 영숫자(한글 포함)/밑줄이며 선언 키워드는 제외합니다. 관계 양 끝에는 선언한 Alias를 사용합니다.
종류가 모호한 문서는 SOURCE의 종류 선택으로 지정할 수 있습니다.

| 다이어그램 | 요소 | 관계 / 본문 |
| --- | --- | --- |
| Use Case | `actor`, `usecase`, `rectangle`, `package`, 중첩 경계·패키지 | 연관 `--`, `-->`, `<--`, `<-->`; include/extend `..>` 또는 `.>` + `<<include>>`/`<<extend>>`, 역방향 `<..`/`<.`; 일반화 `--\|>`/`<\|--` |
| Class | `class`, `abstract class`, `interface`, `enum`, 중첩 `package` | 속성 `+ name: Type = value`, 메서드 `+ name(args): ReturnType`, `+ - # ~`, `{static}`/`{abstract}`; 연관·의존 `..>`·일반화 `--\|>`/`<\|--`·구현 `..\|>`/`<\|..`·집합 `o--`·합성 `*--` |
| Sequence | `participant`, `actor`, 메시지에서 암시적으로 생성되는 참여자 | 동기 `->`/`<-`, 비동기 `->>`/`<<-`, 반환 `-->`/`<--`, 자기 호출, 메시지 이름·순서 |
| State Machine | `state`, `[*]` | 평면 상태, `-->` 전이, 이벤트·가드·액션은 라벨 텍스트로 보존 |

- 연관은 기존 UML 규칙에 따라 Use Case에서 액터↔유스케이스를 연결합니다. include/extend는 유스케이스끼리, 일반화는 같은 종류끼리 연결합니다.
- 열거형은 한 줄에 단순 리터럴 하나를 지원합니다. 그래픽 속성에도 리터럴 편집기를 제공합니다.
- 시퀀스 `-->`는 이 부분집합에서 반환으로 해석합니다. 상태 머신은 연결된 시작·종료점 각각 최대 하나를 저장합니다.
- Use Case/Class/State의 `left to right direction`, `top to bottom direction`을 읽습니다. 배치는 Studio의 격자·경계 배치이며 PlantUML 엔진과 같은 배치를 보장하지 않습니다.
- 원격/로컬 include, 전처리기·매크로·외부 명령, 축약 도형·역할/다중성·탐색 불가(x), 시퀀스 활성/프래그먼트/생성/소멸, 복합·동시 상태/히스토리 등은 객체 편집 범위 밖입니다. 공식 엔진의 지원 범위와 보안 제한은 위 설명을 참고하세요.
- 소스는 4 MiB, 배치 주석 포함 파일은 8 MiB까지 읽습니다. 요소·관계는 약 4,096개, Use Case 경계 중첩은 64단계로 제한합니다.

### 제목·노트·스타일

- `title 제목`과 `title` … `end title`, `caption`, 여러 줄 `header`/`footer`/`legend`를 읽고 캔버스와 PNG/SVG에 표시합니다. 헤더·푸터·범례의 left/center/right 정렬도 보존합니다.
- `note "내용" as N`, `note as N` … `end note`, `note right of Alias` 등 방향별 연결 노트를 지원합니다. 한 줄 `: 내용`, 여러 줄 본문, 한글·줄바꿈·색상과 노트 연결 `N .. Target`을 보존합니다.
- 시퀀스는 `note over A,B`, `note across`, 메시지 다음 `note left`/`note right`도 지원합니다. 연결 노트는 대상 이동을 따라가고 직접 이동하면 수동 배치로 저장합니다.
- 속성의 **다이어그램 제목·설명**에서 제목·caption을 수정합니다. 노트는 캔버스에서 선택해 내용을 수정하고, 도구 메뉴에서 추가할 수 있습니다.
- `skinparam 이름 값`, 블록 `skinparam`, `<style>` 블록과 `hide`/`show`를 원문으로 보관합니다. 그래픽 수정·저장·다시 열기에서도 제거하지 않습니다.
- 미리보기에는 배경색, 도형별 배경·테두리·글자색, 화살표 색상, 제목 글자 크기, `linetype ortho/polyline`, `hide/show empty members` 등을 적용합니다. `#RGB`, `#RRGGBB`와 기본 색상 이름을 지원합니다.
- 해석하지 못하는 스타일 설정과 CSS는 **미리보기 안내**에 표시하고 원문으로 다시 저장합니다. PlantUML의 모든 스타일·마크업 효과와 자동 배치를 재현하는 렌더러는 아닙니다. 지원되지 않는 구조 문법은 파싱 오류로 구분합니다.

공식 문법 참고: [Use Case](https://plantuml.com/use-case-diagram), [Class](https://plantuml.com/class-diagram),
[Sequence](https://plantuml.com/sequence-diagram), [State](https://plantuml.com/state-diagram), [Unicode](https://plantuml.com/unicode).

## 예제

[차량 전체 Use Case](example/sdv_vehicle_usecase.puml): Actor 3개·Use Case 13개·Association 18개·시스템 경계 1개.
**검토용 차량 시스템 설계 초안이며 확정된 자동차 요구사항이 아닙니다.**

[제목·스타일·노트 차량 예제](example/styled_vehicle_usecase.puml) · [클래스](example/basic_class.puml) · [시퀀스](example/basic_sequence.puml) · [상태 머신](example/basic_state.puml) · [예제 안내](example/README.md).

## 미리보기와 객체 캔버스

- 문서를 열면 도면 전체를 비율에 맞춰 중앙에 표시합니다. 화면 맞춤, 너비 맞춤, 높이 맞춤, 100% 중에서 선택합니다. 좁은 창에서는 **맞춤** 메뉴를 사용합니다.
- 긴 도면은 **너비 맞춤**으로 위에서부터, 가로로 넓은 도면은 **높이 맞춤**으로 왼쪽부터 볼 수 있습니다. 100%는 도면 1단위를 화면의 논리 좌표 1포인트로 표시합니다.
- 마우스 휠로 포인터 위치를 기준으로 확대·축소합니다. 미리보기에서 드래그하거나 객체 캔버스에서 Space를 누르고 드래그하면 화면이 이동합니다. 두 화면 모두 가운데 버튼이나 오른쪽 버튼으로 드래그할 수 있습니다.
- 분할선 드래그로 코드 영역의 크기를 조절합니다. 좁거나 세로로 긴 창에서는 코드가 위로 이동합니다. 맞춤 상태에서는 영역에 따라 배율이 다시 계산되고, 수동 조작 후에는 창 크기를 바꿔도 배율과 중심이 유지됩니다.
- F11로 전체 화면을 전환하고 Esc로 돌아옵니다. 도면에 초점이 있을 때 F로 화면 맞춤을 복원합니다.
- SVG 미리보기는 현재 배율과 디스플레이 해상도에 맞춰 보이는 부분을 다시 그립니다. 화면 배율은 SVG·PNG 내보내기 크기에 영향을 주지 않습니다.

## 단축키와 CLI

| 단축키 | 기능 |
| --- | --- |
| Cmd/Ctrl+N / O / S | 새 파일 / 열기 / 저장 |
| Shift+Cmd/Ctrl+S | 다른 이름으로 저장 |
| Cmd/Ctrl+W | 파일 탭 닫기 |
| Cmd/Ctrl+Enter | 소스 적용 |
| Cmd/Ctrl+Z / Shift+Cmd/Ctrl+Z | 실행 취소 / 다시 실행 |
| Cmd/Ctrl+C / V / D | 캔버스 선택 복사 / 붙여넣기 / 복제 |
| Delete / F / Esc | 선택 삭제 / 화면 맞춤 / 연결 취소 |

코드·속성에 입력 중이면 캔버스 삭제·복사·실행 취소 단축키가 텍스트 편집을 가로채지 않습니다.
저장·열기·소스 적용 단축키는 코드 입력 중에도 동작합니다.

```sh
cargo run -- --check example/sdv_vehicle_usecase.puml
cargo run -- --official --export-svg example/sdv_vehicle_usecase.puml /tmp/official.svg
cargo run -- --export example/sdv_vehicle_usecase.puml /tmp/vehicle.png
cargo run -- --export-svg example/sdv_vehicle_usecase.puml /tmp/vehicle.svg
cargo run -- --example /tmp/vehicle.puml
```

## 검증과 구조

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo build
```

- `app.rs`: 파일 탭, 소스·캔버스·속성, 변경 확인과 이미지 출력
- `document.rs`: 단일 `.puml` 문서와 저장 기준, 편집 이력
- `plantuml.rs`, `plantuml/extended.rs`: UI와 분리된 Lexer/Parser/Generator
- `plantuml/common.rs`, `plantuml/style.rs`: 공통 선언·노트·스타일 보존과 미리보기 해석
- `source_editor.rs`: 소스 초안, 적용 기준과 충돌
- `presentation.rs`: `.puml`의 선택적 배치 주석
- `storage.rs`: UTF-8 파일, 원자적 저장, 변경 충돌과 설정
- 기존 `model`·`canvas`·`commands`·`properties`·`scene`·`routing`은 편집 엔진으로 재사용

[아키텍처](docs/architecture.md) · [사용 가이드](docs/user-guide.md) · [변경·검증 보고서](docs/plantuml-report.md) · [검토 체크리스트](docs/release-checklist.md).
