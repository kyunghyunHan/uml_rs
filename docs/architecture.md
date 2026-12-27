# PlantUML 단일 파일 아키텍처

```mermaid
flowchart TD
    File[UTF-8 .puml] <--> Storage[원자적 저장 / 수정 충돌 보호]
    Storage <--> Document[Document: 파일별 소스·모델·이력]
    Document <--> Source[소스 편집기 / 검사 / Apply]
    Source --> Parser[독립 Lexer / Parser]
    Parser --> Model[Diagram / Node / Relation / Sequence]
    Model <--> Canvas[기존 Canvas / 속성]
    Model --> Generator[PlantUML Generator / 재파싱 검증]
    Generator --> Source
    Document --> Presentation[표준 줄 주석에 배치 정보]
    Presentation --> Storage
    Model --> Scene[공통 장면 / PNG / SVG]
```

앱은 `Vec<Document>`로 파일별 탭을 관리한다. 파일 하나는 다이어그램 하나다.
각 Document는 경로·원본 revision·저장된 소스/모델 기준·초안·캔버스 상태·속성 상태·이력을 소유한다.
`Workspace`는 기존 명령/검증 엔진을 재사용하기 위한 메모리 컨테이너이며 파일 저장 형식이 아니다.

Parser/Generator는 UI를 직접 참조하지 않는다. 파서는 후보 모델에서 검증을 마친다.
Apply 실패 시 정상 모델을 유지한다. 그래픽 의미 변경은 깨끗한 소스만 갱신한다.
양쪽 변경이 있으면 Apply/재생성 확인을 요구하며 저장 직전에도 충돌을 검사한다.

소스가 유효하면 저장 시 먼저 적용하고, 소스와 모델의 정규화된 PlantUML 의미를 비교한다.
배치 주석은 별도 파일 없이 수동 좌표·크기·경로·포트·화면 상태만 보관한다. UML 의미는 코드에 있다.
배치 데이터는 Alias로 연결하며 범위·중복·버전을 검증한 뒤 후보 모델에 반영한다.

파일 쓰기는 임시 파일 → sync → 원자적 rename을 사용하고, 기존 파일 권한을 유지한다.
짧은 협력 잠금과 읽었던 원본 bytes 비교로 다른 편집기의 변경을 보호한다.
외부 프로그램이 잠금을 무시하고 비교 직후 변경하는 모든 경쟁 상황을 완전히 배제하는 것은 아니다.
설정 저장은 최근 `.puml` 목록과 테마만 담당한다.
