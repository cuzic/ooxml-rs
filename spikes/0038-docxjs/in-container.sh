#!/bin/sh
# Runs inside the node container (--network none). /up = read-only copy of the
# tag + node_modules; /out = writable. Usage: in-container.sh RUNNAME
# Each demo runs in /out/RUNNAME/<topic>__<name>/ with demo -> /up/demo symlinked
# (demos read ./demo/assets/... and write into cwd).
RUN="$1"
cd /up
for f in $(find demo -mindepth 2 -name '*.ts' | sort); do
  id=$(echo "${f#demo/}" | sed 's#/#__#; s#\.ts$##')
  d=/out/$RUN/$id; mkdir -p $d; ln -sfn /up/demo $d/demo
  ( cd $d && timeout 120 node /up/node_modules/tsx/dist/cli.mjs --tsconfig /up/tsconfig.json /up/$f >stdout.txt 2>stderr.txt; echo $? >exit.txt )
  rm -f $d/demo
done
