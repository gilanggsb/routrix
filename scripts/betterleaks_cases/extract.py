"""Walk Betterleaks rules/*.go and collect Match/NoMatch cases (static, never runs Go)."""
from .go_literals import Evaluator, Unresolved, collect_defs, lex, match_paren

CALLS = {"Match", "NoMatch", "MatchComponent", "NoMatchComponent"}


def extract(files):
    toks_by_file = {f: lex(f.read_text(encoding="utf-8")) for f in files}
    defs = {}
    for toks in toks_by_file.values():
        collect_defs(toks, defs)
    rules, skipped, kinds = {}, {}, {}

    def skip(reason):
        skipped[reason] = skipped.get(reason, 0) + 1

    for f in files:
        toks = toks_by_file[f]
        rule_id = None
        for i, t in enumerate(toks):
            if t == ("id", "ID") and i + 2 < len(toks) and toks[i + 1] == ("op", ":") \
                    and toks[i + 2][0] == "str":
                rule_id = toks[i + 2][1]
            if not (t == ("id", "rulebuilder") and i + 3 < len(toks)
                    and toks[i + 1] == ("op", ".") and toks[i + 2][1] in CALLS
                    and toks[i + 3] == ("op", "(")):
                continue
            kind = toks[i + 2][1]
            kinds[kind] = kinds.get(kind, 0) + 1
            if kind.endswith("Component"):
                skip("component_case")
                continue
            handle_case(toks, i + 3, kind, rule_id, defs, rules, skip)
    return rules, skipped, kinds


def handle_case(toks, open_idx, kind, rule_id, defs, rules, skip):
    try:
        end = match_paren(toks, open_idx)
        ev = Evaluator(defs)
        args = split_args(toks[open_idx + 1:end])
        if rule_id is None:
            raise Unresolved("no_rule_id")
        if len(args) < 2:
            raise Unresolved("arity")
        text = ev.eval_slice(args[1])
        if not isinstance(text, str):
            raise Unresolved("non_string")
        secret = None
        if kind == "Match" and len(args) > 2:
            try:
                secret = ev.eval_slice(args[2])
            except Unresolved:
                secret = None
        text.encode("utf-8")
    except Unresolved as e:
        skip("unresolved:" + str(e))
        return
    except UnicodeEncodeError:
        skip("non_utf8")
        return
    entry = rules.setdefault(rule_id, {"match": [], "no_match": []})
    if kind == "Match":
        entry["match"].append({"text": text, "secret": secret})
    else:
        entry["no_match"].append(text)


def split_args(toks):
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
    return out
