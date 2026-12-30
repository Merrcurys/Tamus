"""Rebuild rust/validate/words.zip using Python and
pip install pymorphy3==2.0.6 pymorphy3-dicts-ru==2.4.417150.4580142
Adapted OpenCorpora data (revision 417150), CC BY-SA 3.0. See RUST.md.
"""
from collections import defaultdict
from itertools import groupby
from pathlib import Path
import re
import zipfile

import pymorphy3

dictionary = pymorphy3.MorphAnalyzer().dictionary
assert dictionary.meta["source_revision"] == "417150"
output = Path(__file__).resolve().parents[1] / "rust/validate/words.zip"


def patterns(pid):
    for prefix, tag, suffix in dictionary.build_paradigm_info(pid):
        if tag.POS == "INFN":
            yield prefix, suffix, "i"
        elif tag.POS == "VERB":
            yield prefix, suffix, "v"
        elif tag.POS == "NOUN" and tag.case == "nomn" and not tag.grammemes.intersection(
            {"Name", "Surn", "Patr", "Geox", "Abbr", "Orgn"}
        ):
            yield prefix, suffix, "n"
        elif tag.POS in {"ADJF", "PRTF"} and tag.case == "nomn":
            yield prefix, suffix, "m"


def rows():
    paradigms = [list(patterns(pid)) for pid in range(len(dictionary.paradigms))]
    forms = defaultdict(set)
    for lemma, (pid, index) in dictionary.words.iteritems():
        if index or not paradigms[pid] or not re.fullmatch("[а-яё]{2,}", lemma):
            continue
        stem = dictionary.build_stem(dictionary.paradigms[pid], 0, lemma)
        for prefix, suffix, kind in paradigms[pid]:
            word = (prefix + stem + suffix).replace("ё", "е")
            forms[word].add(kind + (lemma if kind == "v" else ""))
    for word, values in sorted(forms.items()):
        # Ambiguous forms such as «вести» are not grounds for a warning.
        if len(values) == 1 or values == {"m", "n"}:
            yield word, "n" if "n" in values else next(iter(values))


with zipfile.ZipFile(output, "w") as archive:
    for prefix, group in groupby(rows(), key=lambda row: row[0][:2]):
        data = "".join(f"{word}\t{tag}\n" for word, tag in group)
        archive.writestr(zipfile.ZipInfo(prefix), data, zipfile.ZIP_DEFLATED, 9)
