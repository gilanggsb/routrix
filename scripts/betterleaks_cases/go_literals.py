"""Static Go literal resolver: lexer, string/const/concat/Sprintf evaluator, const table."""
import re


class Unresolved(Exception):
    pass


def unquote(src):
    """Go interpreted string literal body -> str. Raises Unresolved on raw bytes."""
    out, i = [], 0
    simple = {"n": "\n", "t": "\t", "r": "\r", "a": "\a", "b": "\b",
              "f": "\f", "v": "\v", "\\": "\\", '"': '"', "'": "'"}
    while i < len(src):
        c = src[i]
        if c != "\\":
            out.append(c)
            i += 1
            continue
        n = src[i + 1]
        if n in simple:
            out.append(simple[n])
            i += 2
        elif n == "u":
            out.append(chr(int(src[i + 2:i + 6], 16)))
            i += 6
        elif n == "U":
            out.append(chr(int(src[i + 2:i + 10], 16)))
            i += 10
        elif n == "x" or n in "01234567":
            raise Unresolved("raw_byte_escape")
        else:
            raise Unresolved("bad_escape")
    return "".join(out)


TOKEN = re.compile(r"""
    (?P<ws>\s+)
  | (?P<lc>//[^\n]*)
  | (?P<bc>/\*.*?\*/)
  | (?P<raw>`[^`]*`)
  | (?P<str>"(?:[^"\\\n]|\\.)*")
  | (?P<rune>'(?:[^'\\\n]|\\.)+')
  | (?P<id>[A-Za-z_][A-Za-z_0-9]*)
  | (?P<num>[0-9][0-9_]*)
  | (?P<op>:=|\.\.\.|[-+*/%&|^<>=!:.,;(){}\[\]])
""", re.X | re.S)


def lex(text):
    toks, pos = [], 0
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m:
            pos += 1
            continue
        pos = m.end()
        kind = m.lastgroup
        if kind in ("ws", "lc", "bc"):
            continue
        v = m.group()
        if kind == "raw":
            toks.append(("str", v[1:-1].replace("\r", "")))
        elif kind == "str":
            try:
                toks.append(("str", unquote(v[1:-1])))
            except Unresolved as e:
                toks.append(("badstr", str(e)))
        else:
            toks.append((kind, v))
    return toks


def match_paren(toks, i):
    """toks[i] is '(' -> index of its matching ')'."""
    depth = 0
    for j in range(i, len(toks)):
        if toks[j][1] in "([{" and toks[j][0] == "op":
            depth += 1
        elif toks[j][1] in ")]}" and toks[j][0] == "op":
            depth -= 1
            if depth == 0:
                return j
    raise Unresolved("unbalanced")


class Evaluator:
    def __init__(self, defs):
        self.defs = defs
        self.stack = []

    def eval_slice(self, toks):
        val, pos = self.expr(toks, 0)
        if pos != len(toks):
            raise Unresolved("trailing_tokens")
        return val

    def expr(self, t, p):
        val, p = self.term(t, p)
        while p < len(t) and t[p] == ("op", "+"):
            rhs, p = self.term(t, p + 1)
            if isinstance(val, str) != isinstance(rhs, str):
                raise Unresolved("mixed_types")
            val = val + rhs
        return val, p

    def term(self, t, p):
        if p >= len(t):
            raise Unresolved("eof")
        kind, v = t[p]
        if kind == "str":
            val, p = v, p + 1
        elif kind == "badstr":
            raise Unresolved(v)
        elif kind == "num":
            val, p = int(v.replace("_", "")), p + 1
        elif kind == "op" and v == "(":
            end = match_paren(t, p)
            val, p = self.eval_slice(t[p + 1:end]), end + 1
        elif kind == "id":
            val, p = self.ident(t, p)
        else:
            raise Unresolved("unsupported_expr")
        while p < len(t) and t[p] == ("op", "["):
            end = match_paren(t, p)
            val, p = self.slice(val, t[p + 1:end]), end + 1
        return val, p

    def slice(self, val, inner):
        if not isinstance(val, str):
            raise Unresolved("slice_non_string")
        parts = [[]]
        for tok in inner:
            if tok == ("op", ":"):
                parts.append([])
            else:
                parts[-1].append(tok)
        if len(parts) != 2:
            raise Unresolved("index_expr")
        lo = self.eval_slice(parts[0]) if parts[0] else 0
        hi = self.eval_slice(parts[1]) if parts[1] else len(val)
        if not (isinstance(lo, int) and isinstance(hi, int)) or hi > len(val):
            raise Unresolved("slice_bounds")
        if any(ord(c) > 127 for c in val):
            raise Unresolved("slice_non_ascii")
        return val[lo:hi]

    def ident(self, t, p):
        name = t[p][1]
        if p + 2 < len(t) and t[p + 1] == ("op", ".") and t[p + 2][0] == "id":
            full = name + "." + t[p + 2][1]
            if p + 3 < len(t) and t[p + 3] == ("op", "("):
                end = match_paren(t, p + 3)
                args = self.args(t[p + 4:end])
                return self.call(full, args), end + 1
            raise Unresolved("selector:" + full)
        if p + 1 < len(t) and t[p + 1] == ("op", "("):
            raise Unresolved("call:" + name)
        return self.lookup(name), p + 1

    def args(self, toks):
        out, cur, depth = [], [], 0
        for tok in toks:
            if tok[0] == "op" and tok[1] in "([{":
                depth += 1
            elif tok[0] == "op" and tok[1] in ")]}":
                depth -= 1
            if depth == 0 and tok == ("op", ","):
                out.append(cur)
                cur = []
            else:
                cur.append(tok)
        if cur:
            out.append(cur)
        return [self.eval_slice(a) for a in out]

    def call(self, name, a):
        if name == "strings.Repeat" and len(a) == 2 and isinstance(a[1], int) \
                and isinstance(a[0], str) and 0 <= a[1] <= 100000:
            return a[0] * a[1]
        if name == "strings.ToUpper" and len(a) == 1 and isinstance(a[0], str):
            return a[0].upper()
        if name == "strings.ToLower" and len(a) == 1 and isinstance(a[0], str):
            return a[0].lower()
        if name == "fmt.Sprintf" and a and isinstance(a[0], str):
            if re.fullmatch(r"(?:[^%]|%%|%s)*", a[0]) and \
                    a[0].count("%s") == len(a) - 1 and \
                    all(isinstance(x, str) for x in a[1:]):
                parts = a[0].replace("%%", "\0").split("%s")
                res = parts[0]
                for arg, part in zip(a[1:], parts[1:]):
                    res += arg + part
                return res.replace("\0", "%")
        raise Unresolved("call:" + name)

    def lookup(self, name):
        if name in self.stack:
            raise Unresolved("cyclic")
        entries = self.defs.get(name)
        if not entries:
            raise Unresolved("ident:" + name)
        if len(entries) > 1 and len({tuple(e) for e in entries}) > 1:
            raise Unresolved("ambiguous_ident")
        self.stack.append(name)
        try:
            return self.eval_slice(entries[0])
        finally:
            self.stack.pop()


def collect_defs(toks, defs):
    """Package-level `const|var NAME [type] = expr` (single or grouped)."""
    i, n = 0, len(toks)
    while i < n:
        if toks[i] in (("id", "const"), ("id", "var")):
            j = i + 1
            if j < n and toks[j] == ("op", "("):
                end = match_paren(toks, j)
                grab_block(toks[j + 1:end], defs)
                i = end
            else:
                grab_block(line_tokens(toks, j), defs)
        i += 1


def line_tokens(toks, j):
    """Tokens of one declaration: until the next top-level keyword."""
    out, depth = [], 0
    while j < len(toks):
        t = toks[j]
        if depth == 0 and t[0] == "id" and t[1] in ("const", "var", "func", "type") and out:
            break
        if t[0] == "op" and t[1] in "([{":
            depth += 1
        elif t[0] == "op" and t[1] in ")]}":
            depth -= 1
        out.append(t)
        j += 1
    return out


def starts_decl(toks, q):
    nxt = toks[q + 1] if q + 1 < len(toks) else None
    if nxt == ("op", "="):
        return True
    return bool(nxt and nxt[0] == "id" and q + 2 < len(toks) and toks[q + 2] == ("op", "="))


def grab_block(toks, defs):
    k = 0
    while k < len(toks):
        if toks[k][0] == "id" and k + 1 < len(toks):
            m = k + 1
            if toks[m][0] == "id":
                m += 1
            if m < len(toks) and toks[m] == ("op", "="):
                rest, depth = [], 0
                q = m + 1
                while q < len(toks):
                    t = toks[q]
                    if t[0] == "op" and t[1] in "([{":
                        depth += 1
                    elif t[0] == "op" and t[1] in ")]}":
                        depth -= 1
                    if depth == 0 and t[0] == "id" and q > m + 1 and starts_decl(toks, q) \
                            and (toks[q - 1][0] in ("str", "num", "id")
                                 or toks[q - 1] in (("op", ")"), ("op", "]"))):
                        break
                    rest.append(t)
                    q += 1
                defs.setdefault(toks[k][1], []).append(rest)
                k = q
                continue
        k += 1
