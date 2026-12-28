#!/bin/sh
# Downloads the raw corpora used to BUILD the model. Never used at run time.
set -e
mkdir -p .cache && cd .cache
F=https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018
T=https://downloads.tatoeba.org/exports/per_language
get() { [ -s "$2" ] || { curl -fsSL --retry 3 -o "$2.tmp" "$1" && mv "$2.tmp" "$2"; }; }
get $F/ru/ru_full.txt ru_full.txt
get $F/en/en_full.txt en_full.txt
get $T/rus/rus_sentences.tsv.bz2 rus.tsv.bz2
get $T/eng/eng_sentences.tsv.bz2 eng.tsv.bz2
for l in rus eng; do [ -s $l.tsv ] || bunzip2 -k $l.tsv.bz2; done
ls -la
