# BASIC VM

Rust 표준 라이브러리만 사용하는 라인 넘버 BASIC의 스택 바이트코드 VM MVP.
외부 의존성 없음. Rust 1.70 이상.

## 실행

```sh
cargo run -- examples/count.bas
cargo run -- examples/fibonacci.bas
cargo run -- --dump examples/count.bas
cargo test
```

파일 대신 stdin으로도 프로그램을 받을 수 있다.

```sh
printf '10 PRINT 2 + 3 * 4\n20 END\n' | cargo run -- -
```

`--dump`는 실행 전에 바이트코드를 stderr로 출력한다. BASIC의 PRINT 출력은 stdout으로 분리된다.

## 문법

```basic
10 LET A = 1
20 PRINT A
30 A = A + 1
40 IF A <= 10 THEN 20
50 END
```

- 라인 번호는 필수이며 뒤에 공백이 필요하다. 번호 순서대로 실행하고 중복 번호는 오류.
- 한 라인에 한 문장. 키워드와 변수 이름은 대소문자 무시.
- `LET X = expr` 또는 `X = expr`, `PRINT expr`, `GOTO n`, `IF expr THEN n`, `END`.
- `REM`, 작은따옴표 주석, 빈 라인 허용. 프로그램 끝에 HALT 자동 추가.
- `f64` 숫자(정수, 소수), 변수, 괄호, 단항 +/-, 이항 + - * /, 비교 = <> < <= > >=.
- 초기화하지 않은 전역 변수는 0. 비교는 0 또는 1. IF는 0이 거짓, 그 외는 참. 0으로 나누면 런타임 오류.
- 문자열, 배열, INPUT, FOR/NEXT, GOSUB/RETURN, 콜론으로 한 줄에 여러 문장, REPL은 아직 없음.

## 내부 구조

```text
source -> scanner -> compiler -> Chunk -> VM
                     |             |
                 Pratt parser      +-- code: Vec<u8>
                 label fixups      +-- constants: Vec<f64>
                                   +-- globals: Vec<String>
                                   +-- lines: Vec<u32>
```

- `scanner.rs`: 각 BASIC 라인의 텍스트를 토큰으로 변환.
- `compiler.rs`: 라인 정렬, Pratt/precedence-climbing 표현식 파서. AST 없이 직접 바이트코드 생성. 모든 라인의 위치를 알게 된 후 GOTO/IF 점프 주소를 패치.
- `chunk.rs`: Opcode, 상수 풀, 전역 변수 슬롯, 소스 라인 정보, 디스어셈블러.
- `vm.rs`: instruction pointer, operand stack, 전역 변수 슬롯. 실행 중에는 토큰이나 AST를 참조하지 않음.
- `lib.rs`: 다른 Rust 프로그램에서 사용할 compile / interpret API.
- `main.rs`: CLI.

## Bytecode ABI

Opcode는 1byte, 피연산자가 있는 명령은 이어서 4byte little-endian u32.
점프는 절대 바이트 오프셋, 전역 변수/상수 접근은 슬롯 인덱스.

| Opcode | Operand | Stack effect |
|---|---|---|
| Constant | constant index | +1 |
| GetGlobal | global slot | +1 |
| SetGlobal | global slot | -1 |
| Add/Sub/Mul/Div | - | -1 (pop rhs, lhs; push result) |
| Neg | - | 0 |
| Eq/Ne/Lt/Le/Gt/Ge | - | -1 |
| Print | - | -1 |
| Jump | offset | 0 |
| JumpIfFalse | offset | -1 (always pop condition) |
| Halt | - | 0 |

예를 들어 `10 PRINT 2 + 3 * 4`의 예상 디스어셈블:

```text
0000     10  Constant 0 (2)
0005     10  Constant 1 (3)
0010     10  Constant 2 (4)
0015     10  Mul
0016     10  Add
0017     10  Print
0018     10  Halt
```

예상 출력: 14

IF는 조건식이 남긴 값을 JumpIfFalse로 꺼내며, 참이면 패치된 Jump를 실행하고 거짓이면 Jump 뒤로 건너뛴다. 모든 정상 문장은 operand stack을 처음 상태로 되돌린다.

## 현재 한계 / 다음 단계

1. FOR/NEXT는 우선 컴파일러에서 반복문 시작/종료 주소와 변수 슬롯을 관리.
2. GOSUB/RETURN 추가 시 별도의 return address stack 구현.
3. 문자열 도입 시 `f64` 대신 `Value` enum (Number/String 등) 도입.
4. REPL은 라인 번호별 편집 버퍼와 RUN/LIST/NEW 명령을 VM 외부에 구현.

자신이 작성한 BASIC 코드의 무한 루프는 Ctrl+C로 중단해야 한다.
이 프로젝트는 신뢰된 소스에서 컴파일한 Chunk 실행을 전제로 하며, 외부 바이트코드를 검증하는 sandbox나 bytecode 파일 포맷은 제공하지 않는다.

제작 환경에는 cargo/rustc가 설치되어 있지 않아 실행 테스트를 직접 수행하지 못했다.
포함된 9개의 통합 테스트는 로컬 Rust 환경에서 `cargo test`로 실행할 수 있다.
