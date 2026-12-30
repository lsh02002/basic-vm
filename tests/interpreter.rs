use basic_vm::{chunk::Op, compiler::compile, interpret};

fn output(source: &str) -> String {
    let mut bytes = Vec::new();
    interpret(source, &mut bytes).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn precedence_and_associativity() {
    assert_eq!(output("10 PRINT 2 + 3 * 4\n20 PRINT (2 + 3) * 4\n30 PRINT 8 / 4 / 2\n40 PRINT -2 * -3\n50 PRINT .5 + 1.5"), "14\n20\n1\n6\n2\n");
}

#[test]
fn variables_case_insensitive_and_default_zero() {
    assert_eq!(output("10 PRINT missing\n20 let Foo = 7\n30 fOO = foo + 1\n40 print FOO"), "0\n8\n");
}

#[test]
fn numeric_line_order_and_forward_jump() {
    assert_eq!(output("40 PRINT 2\n20 GOTO 40\n10 PRINT 1\n30 PRINT 999\n50 END"), "1\n2\n");
}

#[test]
fn backward_jump_and_condition() {
    assert_eq!(output(include_str!("../examples/count.bas")), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
    assert_eq!(output(include_str!("../examples/fibonacci.bas")), "0\n1\n1\n2\n3\n5\n8\n13\n21\n34\n");
}

#[test]
fn comparisons_and_truthiness() {
    assert_eq!(output("10 PRINT 1 = 1\n20 PRINT 1 <> 1\n30 PRINT 1 < 2\n40 PRINT 1 <= 1\n50 PRINT 2 > 1\n60 PRINT 2 >= 1\n70 IF -3 THEN 90\n80 PRINT 999\n90 PRINT 42"), "1\n0\n1\n1\n1\n1\n42\n");
    assert_eq!(output("10 IF 0 THEN 30\n20 PRINT 1\n30 END"), "1\n");
}

#[test]
fn remarks_and_fallthrough() {
    assert_eq!(output("10 GOTO 30\n20 PRINT 999\n30 REM no-op target ! 한글\n40 PRINT 1 ' comment\n50 REM last"), "1\n");
    assert_eq!(output(""), "");
    assert_eq!(output("10 GOTO 20\n20 REM tail"), "");
}

#[test]
fn errors_have_basic_line_numbers() {
    assert!(compile("10 GOTO 900").unwrap_err().contains("line 10"));
    assert!(compile("10 PRINT 2 +").unwrap_err().contains("line 10"));
    assert!(compile("10 PRINT 1 2").is_err());
    assert!(compile("10 PRINT 1\n10 END").is_err());
    assert!(compile("PRINT 1").is_err());
    assert!(compile("10 GOTO 1.5").is_err());
    let err = interpret("100 PRINT 1 / 0", &mut Vec::new()).unwrap_err();
    assert!(err.contains("line 100") && err.contains("division by zero"));
}

#[test]
fn actual_bytecode_and_patched_absolute_targets() {
    let chunk = compile("10 GOTO 30\n20 PRINT 9\n30 PRINT 1").unwrap();
    assert_eq!(chunk.code[0], Op::Jump as u8);
    assert_eq!(chunk.read_arg(1).unwrap(), 11);
    assert_eq!(chunk.code[11], Op::Constant as u8);
    assert_eq!(chunk.code.len(), chunk.lines.len());
    assert!(chunk.disassemble().unwrap().contains("Jump 11"));
}

#[test]
fn stop_before_following_statements() {
    assert_eq!(output("10 PRINT 1\n20 END\n30 PRINT 2"), "1\n");
}

#[test]
fn print_string() {
    assert_eq!(
        output("10 PRINT \"Hello, World!\""),
        "Hello, World!\n"
    );
}

#[test]
fn print_korean() {
    assert_eq!(
        output("10 PRINT \"안녕하세요\""),
        "안녕하세요\n"
    );
}

#[test]
fn print_empty_string() {
    assert_eq!(
        output("10 PRINT \"\""),
        "\n"
    );
}

#[test]
fn unterminated_string() {
    assert!(compile("10 PRINT \"Hello").is_err());
}

#[test]
fn string_variable() {
    assert_eq!(
        output("10 A$ = \"Hello\"\n20 PRINT A$"),
        "Hello\n"
    );
}

#[test]
fn string_concat() {
    assert_eq!(
        output("10 PRINT \"Hello\" + \" World\""),
        "Hello World\n"
    );
}

#[test]
fn string_comparison() {
    assert_eq!(
        output("10 PRINT \"ABC\" = \"ABC\""),
        "1\n"
    );
}

#[test]
fn default_string() {
    assert_eq!(output("10 PRINT A$"), "\n");
}

#[test]
fn string_type_mismatch() {
    assert!(
        interpret("10 A$ = 10", &mut Vec::new())
            .is_err()
    );
}

#[test]
fn print_semicolon() {
    assert_eq!(
        output("10 PRINT \"A\"; 100; \"B\""),
        "A100B\n"
    );
}

#[test]
fn print_without_newline() {
    assert_eq!(
        output(
            "10 PRINT \"Hello \";\n\
             20 PRINT \"World\""
        ),
        "Hello World\n"
    );
}

#[test]
fn print_mixed_separators() {
    assert_eq!(
        output("10 PRINT \"A\"; \"B\", \"C\""),
        "AB\tC\n"
    );
}

#[test]
fn list_range() {
    assert_eq!(
        output(
            "10 REM FIRST\n\
             20 REM SECOND\n\
             30 REM THIRD\n\
             40 LIST 10-20"
        ),
        "10 REM FIRST\n20 REM SECOND\n"
    );
}

#[test]
fn list_single_line() {
    assert_eq!(
        output(
            "10 REM FIRST\n\
             20 REM SECOND\n\
             30 LIST 20"
        ),
        "20 REM SECOND\n"
    );
}

#[test]
fn list_all() {
    assert_eq!(
        output(
            "10 REM HELLO\n\
             20 LIST"
        ),
        "10 REM HELLO\n20 LIST\n"
    );
}

#[test]
fn renum_program() {
    use basic_vm::editor::Editor;

    let mut editor = Editor::default();

    editor.insert(5, "PRINT 100");
    editor.insert(17, "GOTO 5");

    editor.renum(10, 0, 10).unwrap();

    assert_eq!(
        editor.source(),
        "10 PRINT 100\n20 GOTO 10\n"
    );
}

#[test]
fn renum_preserves_strings() {
    use basic_vm::editor::Editor;

    let mut editor = Editor::default();

    editor.insert(5, "PRINT \"GOTO 5\"");

    editor.renum(10, 0, 10).unwrap();

    assert_eq!(
        editor.source(),
        "10 PRINT \"GOTO 5\"\n"
    );
}

#[test]
fn print_tab() {
    assert_eq!(
        output("10 PRINT \"A\"; TAB(5); \"B\""),
        "A   B\n"
    );
}

#[test]
fn print_spc() {
    assert_eq!(
        output("10 PRINT \"A\"; SPC(3); \"B\""),
        "A   B\n"
    );
}

#[test]
fn tab_next_line() {
    assert_eq!(
        output("10 PRINT \"ABCDE\"; TAB(3); \"X\""),
        "ABCDE\n  X\n"
    );
}

#[test]
fn tab_without_newline() {
    assert_eq!(
        output("10 PRINT TAB(5)\n20 PRINT \"X\""),
        "    X\n"
    );
}

#[test]
fn print_blank_line() {
    assert_eq!(output("10 PRINT"), "\n");
}

#[test]
fn locate_position() {
    assert_eq!(
        output("10 LOCATE 5,10"),
        "\x1b[5;10H"
    );
}

#[test]
fn locate_column() {
    assert_eq!(
        output("10 LOCATE ,20"),
        "\x1b[20G"
    );
}

#[test]
fn locate_cursor() {
    assert_eq!(
        output("10 LOCATE ,,0"),
        "\x1b[?25l"
    );
}

#[test]
fn locate_and_tab() {
    assert_eq!(
        output(
            "10 LOCATE 5,10\n\
             20 PRINT TAB(12); \"X\""
        ),
        "\x1b[5;10H  X\n"
    );
}

#[test]
fn input_with_prompt() {
    use std::io::Cursor;
    use basic_vm::{compiler::compile, vm::Vm};

    let chunk = compile(
        "10 INPUT \"Name: \", NAME$\n\
         20 PRINT NAME$"
    ).unwrap();

    let mut input = Cursor::new(b"Rust\n");
    let mut output = Vec::new();

    Vm::new(&chunk)
        .run_with_input(&mut input, &mut output)
        .unwrap();

    assert_eq!(
        String::from_utf8(output).unwrap(),
        "Name: Rust\n"
    );
}

#[test]
fn trace_on_off() {
    assert_eq!(
        output(
            "10 TRON\n\
             20 PRINT 100\n\
             30 TROFF\n\
             40 PRINT 200"
        ),
        "[20]100\n[30]200\n"
    );
}

#[test]
fn swap_number() {
    assert_eq!(
        output(
            "10 A = 10\n\
             20 B = 20\n\
             30 SWAP A, B\n\
             40 PRINT A\n\
             50 PRINT B"
        ),
        "20\n10\n"
    );
}

#[test]
fn swap_string() {
    assert_eq!(
        output(
            "10 A$ = \"HELLO\"\n\
             20 B$ = \"WORLD\"\n\
             30 SWAP A$, B$\n\
             40 PRINT A$\n\
             50 PRINT B$"
        ),
        "WORLD\nHELLO\n"
    );
}

#[test]
fn swap_type_mismatch() {
    assert!(compile("10 SWAP A, B$").is_err());
}

#[test]
fn read_data_numbers() {
    assert_eq!(
        output(
            "10 READ A, B\n\
             20 PRINT A + B\n\
             30 DATA 10, 20"
        ),
        "30\n"
    );
}

#[test]
fn read_data_strings() {
    assert_eq!(
        output(
            "10 READ A$\n\
             20 PRINT A$\n\
             30 DATA \"HELLO\""
        ),
        "HELLO\n"
    );
}

#[test]
fn out_of_data() {
    let error = interpret(
        "10 READ A, B\n20 DATA 100",
        &mut Vec::new()
    ).unwrap_err();

    assert!(error.contains("Out of DATA"));
}