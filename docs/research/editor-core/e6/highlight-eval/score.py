# Scores highlighters against the hand-labelled samples (code-images.md §1.3-1.4). The samples came from private
# notes and aren't in the repo; any JSONL in the formats below works.
#
#   python3 score.py LABELLED.jsonl CANDIDATE.jsonl…
#
# The first file has the labels; every other file has one line per block, in the same order, of
# {"<candidate>": "<class digit per byte>" or null (shown plain)}.
#
# A labelled shell sample ({"text", "labels"}, a class digit per byte): units are §1.3's parts, word runs or single
# symbols, a part's class its first byte's. "false" is the share of parts the labels call plain that the candidate
# colours; "missed" the share of coloured parts it leaves plain.
#
# An unlabelled sample ({"text", "holds", "colour"}, colour one of code / either / plain): per verdict, the share of
# parts each candidate colours. pile shows every unlabelled fence plain, so it colours none.
import collections, json, re, sys

PART = re.compile(rb'[A-Za-z0-9_\x80-\xff]+|[^\sA-Za-z0-9_\x80-\xff]')
NAMES = ['plain', 'comment', 'string', 'number', 'keyword', 'type', 'function', 'constant', 'operator']

gold = [json.loads(l) for l in open(sys.argv[1])]
cands = collections.defaultdict(list)
for path in sys.argv[2:]:
    for line in open(path):
        for name, v in json.loads(line).items():
            cands[name].append(v)

for name, vs in cands.items():
    assert len(vs) == len(gold), (name, len(vs))
    k = collections.Counter()
    confusion = collections.Counter()
    for g, v in zip(gold, vs):
        text = g['text'].encode()
        assert v is None or len(v) == len(text), (name, len(v), len(text))
        for m in PART.finditer(text):
            p = m.start()
            got = v[p] if v else '0'
            if 'labels' not in g:
                k[(g['colour'], 'parts')] += 1
                k[(g['colour'], 'coloured')] += got != '0'
                continue
            want = g['labels'][p]
            k['parts'] += 1
            k['agree'] += want == got
            if want == '0':
                k['plain'] += 1
                k['false'] += got != '0'
            else:
                k['styled'] += 1
                k['missed'] += got == '0'
            if want != got:
                confusion[(NAMES[int(want)], NAMES[int(got)])] += 1
    if 'labels' not in gold[0]:
        blocks = collections.Counter(g['colour'] for g in gold)
        cells = [f"{c} ({blocks[c]} blocks) {k[(c, 'coloured')] / k[(c, 'parts')]:.1%}" for c in ('plain', 'either', 'code')]
        print(f"{name:14} parts coloured: " + ', '.join(cells))
        continue
    print(f"{name:14} agree {k['agree'] / k['parts']:.1%}  false {k['false'] / k['plain']:.1%}  "
          f"missed {k['missed'] / k['styled']:.1%}  ({k['parts']} parts, {k['plain']} plain)")
    top = ', '.join(f'{w}→{g} {n}' for (w, g), n in confusion.most_common(5))
    print(f"{'':14} top disagreements: {top}")
