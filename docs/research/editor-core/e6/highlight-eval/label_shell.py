# Draft labels for the hand-labelled shell sample (code-images.md §1.3, caveat 1).
#
# The policy, which is what a calm shell highlighter colours ("arguments plain"):
#   comment   `#` at a word start, to the end of the line
#   string    quoted text with its quotes ('…', "…", $'…'), here-document bodies and delimiters
#   keyword   reserved words (if then else elif fi for in while until do done case esac function select time)
#             and the declaring builtins (export local declare readonly typeset unset alias)
#   function  the word in command position: line start, after | || && ; & $( ` ( { and after sudo/env/xargs/…
#   constant  parameter expansions: $NAME ${…} $1 $@ $? $$ $# $!
#   operator  | || && ; ;; & redirections (> >> < 2> 2>&1 &> <<< <<) $( ) ` ( ) { } [[ ]] and the `=` of an
#             assignment
#   plain     everything else: arguments, flags, paths, numbers, assignment names and values, prompts, output,
#             and documentation placeholders written `<name>` (they read as one word, not as redirections)
#
# This script writes the draft; the draft was then read block by block and corrected by hand in
# `corrections.json`, which `make_sample.py` applies.
# Classes: 0 plain 1 comment 2 string 3 number 4 keyword 5 type 6 function 7 constant 8 operator.
import re

RESERVED = {'if', 'then', 'else', 'elif', 'fi', 'for', 'while', 'until', 'do', 'done', 'case', 'esac',
            'function', 'select', 'time', 'in', '!'}
KEEP_CMD = {'if', 'then', 'else', 'elif', 'while', 'until', 'do', 'time', '!', '{', '('}
DECLARE = {'export', 'local', 'declare', 'readonly', 'typeset', 'unset', 'alias'}
PREFIX = {'sudo', 'env', 'xargs', 'nohup', 'exec', 'command', 'nice', 'watch', 'timeout'}
WORD_END = set(' \t\n|&;()<>`')
VAR = re.compile(r'\$(\{[^}\n]*\}|[A-Za-z_][A-Za-z0-9_]*|[0-9@?$#!*-])')
PLACEHOLDER = re.compile(r'<[A-Za-z_][A-Za-z0-9_ .:/|,-]*>')


def label(text):
    out = ['0'] * len(text)
    i, n = 0, len(text)
    cmd = True          # the next word is in command position
    after_for = False   # `for NAME` waits for `in`
    case_in = False     # `case WORD` waits for `in`
    heredocs = []       # delimiters waiting for the end of the line

    def paint(a, b, c):
        for k in range(a, b):
            out[k] = c

    def quoted(j):
        """End of a quoted string starting at j (exclusive), spanning lines. A command substitution inside double
        quotes, quotes and all, is part of the string."""
        q = text[j]
        k = j + 1
        while k < n and text[k] != q:
            if q == '"' and text[k] == '\\':
                k += 2
            elif q == '"' and text.startswith('$(', k):
                depth, k = 1, k + 2
                while k < n and depth:
                    if text[k] in '"\'':
                        k = quoted(k)
                        continue
                    depth += {'(': 1, ')': -1}.get(text[k], 0)
                    k += 1
            else:
                k += 1
        return min(k + 1, n)

    def word_end(j):
        k = j
        while k < n and text[k] not in WORD_END:
            if text[k] in '"\'':
                k = quoted(k)
            elif text[k] == '\\':
                k += 2
            elif text.startswith('$(', k) and not text.startswith('$((', k):
                break  # a command substitution is its own token
            elif text.startswith('${', k):
                e = text.find('}', k)
                k = n if e < 0 else e + 1
            else:
                k += 1
        return min(k, n)

    def paint_word_parts(a, b):
        """Quotes and expansions inside an argument word."""
        k = a
        while k < b:
            if text[k] in '"\'':
                e = min(quoted(k), b)
                paint(k, e, '2')
                k = e
            elif text[k] == '\\':
                k += 2
            else:
                m = VAR.match(text, k)
                if m:
                    paint(k, m.end(), '7')
                    k = m.end()
                else:
                    k += 1

    while i < n:
        c = text[i]
        if c == '\n':
            for d in heredocs:  # here-document bodies, then their closing delimiter
                j = i + 1
                while j < n:
                    e = text.find('\n', j)
                    e = n if e < 0 else e
                    paint(j, e, '2')
                    if text[j:e].strip() == d:
                        j = e
                        break
                    j = e + 1
                i = j
            heredocs = []
            if i < n and text[i] == '\n':
                cont = i > 0 and text[i - 1] == '\\'
                cmd = cmd if cont else True
                i += 1
            continue
        if c in ' \t':
            i += 1
            continue
        if c == '#':
            e = text.find('\n', i)
            e = n if e < 0 else e
            paint(i, e, '1')
            i = e
            continue
        if c == '\\':
            i += 2
            continue
        # A console prompt at a line start.
        if c == '$' and (i == 0 or text[i - 1] == '\n') and text.startswith('$ ', i):
            i += 2
            continue
        m = PLACEHOLDER.match(text, i)
        if m:
            i = m.end()
            cmd = False
            continue
        if text.startswith('<<', i) and not text.startswith('<<<', i):
            m = re.match(r"<<-?\s*(['\"]?)([A-Za-z_][A-Za-z0-9_]*)\1", text[i:])
            if m:
                dash = 3 if text.startswith('<<-', i) else 2
                paint(i, i + dash, '8')
                paint(i + dash, i + m.end(), '2')
                heredocs.append(m.group(2))
                i += m.end()
                continue
        m = re.compile(r'[0-9]*(>&[0-9-]|&>>|&>|>>|>|<<<|<)').match(text, i)
        if m:
            paint(i, m.end(), '8')
            i = m.end()
            continue
        for op in ('||', '&&', ';;', '|', ';', '&'):
            if text.startswith(op, i):
                paint(i, i + len(op), '8')
                i += len(op)
                cmd = True
                break
        else:
            op = None
        if op:
            continue
        if text.startswith('$((', i):
            e = text.find('))', i)
            e = n if e < 0 else e + 2
            paint(i, i + 3, '8')
            for m in re.finditer(r'[0-9]+|\$?[A-Za-z_][A-Za-z0-9_]*', text[i + 3:e - 2]):
                paint(i + 3 + m.start(), i + 3 + m.end(), '3' if m.group()[0].isdigit() else '7')
            paint(e - 2, e, '8')
            i = e
            continue
        if text.startswith('$(', i):
            paint(i, i + 2, '8')
            i += 2
            cmd = True
            continue
        if c in '()`{}' or (cmd and text.startswith('[[', i)) or text.startswith(']]', i):
            ln = 2 if text.startswith('[[', i) or text.startswith(']]', i) else 1
            paint(i, i + ln, '8')
            i += ln
            cmd = ln == 1 and c in '(`{' and not (c == '(' and i > 1 and text[i - 2] == '=')  # NAME=( is an array
            continue
        if c in '"\'' or text.startswith("$'", i):
            e = quoted(i + (c == '$'))
            paint(i, e, '2')
            i = e
            # A quoted word in command position is a quoted string, as every highlighter shows it.
            cmd = False
            continue
        m = VAR.match(text, i)
        if m and (m.end() >= n or text[m.end()] in WORD_END):
            paint(i, m.end(), '7')
            i = m.end()
            cmd = False
            continue
        e = max(word_end(i), i + 1)
        w = text[i:e]
        if after_for:
            after_for = False
            i = e
            continue
        if w == 'in' and case_in:
            paint(i, e, '4')
            case_in = False
            i = e
            continue
        if cmd:
            am = re.match(r'[A-Za-z_][A-Za-z0-9_]*(\[[^\]]*\])?\+?=', w)
            if w in RESERVED:
                paint(i, e, '4')
                cmd = w in KEEP_CMD
                after_for = w in ('for', 'select')
                case_in = w == 'case'
                if w == 'function':
                    j = e
                    while j < n and text[j] in ' \t':
                        j += 1
                    k = word_end(j)
                    paint(j, k, '6')
                    e = k
                i = e
                continue
            if am:
                eq = i + am.end() - 1
                paint(eq, eq + 1, '8')
                paint_word_parts(eq + 1, e)
                i = e
                continue  # an assignment keeps the command position
            if w in DECLARE:
                paint(i, e, '4')
                cmd = False
                i = e
                # NAME=value arguments after a declaration
                continue
            paint(i, e, '6')
            paint_word_parts(i, e) if any(q in w for q in '"\'$') else None
            cmd = w in PREFIX
            i = e
            continue
        # An argument: plain, apart from quotes and expansions inside it.
        am = re.match(r'[A-Za-z_][A-Za-z0-9_]*=', w)
        prev = text[:i].rstrip().split()[-1:] if i else []
        if am and prev and prev[0] in DECLARE:
            paint(i + am.end() - 1, i + am.end(), '8')
        paint_word_parts(i, e)
        i = e
    return ''.join(out)
