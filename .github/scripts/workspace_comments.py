"""Identify comments in GPUI workspace files without printing their contents."""
import io
import re
import tokenize

C_FAMILY = {".rs", ".m", ".mm", ".h", ".c", ".cc", ".cpp", ".hpp", ".swift",
            ".java", ".js", ".jsx", ".ts", ".tsx", ".css", ".json", ".jsonc"}
RUST = re.compile(r'\b(?:b|c)?r(?P<hash>#{0,255})".*?"(?P=hash)|'
                  r""""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\\n])'|(?P<comment>//[^\n]*|/\*)""", re.S)
C_STYLE = re.compile(r'\bR"(?P<tag>[^()\s\\]{0,16})\(.*?\)(?P=tag)"|'
                     r'''"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\\n])*'|(?P<comment>//[^\n]*|/\*)''', re.S)
HASH_STYLE = re.compile(r'''""".*?"""|'''+ "'''.*?'''|" +
                        r'''"(?:\\.|[^"\\])*"|'[^'\n]*'|(?P<comment>#[^\n]*)''', re.S)


def comment_line(path, data):
    ext = path.suffix.lower()
    if ext in {".svg", ".xml", ".html", ".sheepicon", ".md"}:
        match = re.search(b'<!--', data)
        if match:
            return data.count(b'\n', 0, match.start()) + 1
        if ext != ".sheepicon":
            return
    if ext == ".py":
        for token in tokenize.tokenize(io.BytesIO(data).readline):
            if token.type == tokenize.COMMENT:
                return token.start[0]
        return
    if ext in {".toml", ".sh", ".yaml", ".yml"} or path.name in {"Cargo.lock", "Makefile"}:
        lexer = HASH_STYLE
    elif ext in C_FAMILY or ext == ".sheepicon":
        lexer = RUST if ext == ".rs" else C_STYLE
    else:
        return
    source = data.decode("utf-8")
    for token in lexer.finditer(source):
        if token.group("comment"):
            return source.count("\n", 0, token.start()) + 1
