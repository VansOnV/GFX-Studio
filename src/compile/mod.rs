//! ActionScript 2 source to bytecode. The source is turned into p-code text,
//! which `pcode::assemble` writes out as bytes.
mod gen;
mod lex;
mod parse;

/// P-code text for a script or a class.
pub fn compile(source: &str) -> Result<String, String> {
    match parse::parse(source)? {
        parse::Source::Script(body) => gen::script(&body),
        parse::Source::Class(class) => gen::class(&class),
    }
}
