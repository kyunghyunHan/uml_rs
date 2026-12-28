#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
mkdir -p target
tmp=$(mktemp target/plantuml.XXXXXX)
trap 'rm -f "$tmp"' EXIT
version=1.2026.3
curl -fLsS "https://repo.maven.apache.org/maven2/net/sourceforge/plantuml/plantuml/$version/plantuml-$version.jar" -o "$tmp"
echo "4040ba87f579099cc1854b78dc938274458177b93983df6b7283a931a38b3938  $tmp" | shasum -a 256 -c -
mv "$tmp" target/plantuml.jar
