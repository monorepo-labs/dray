#!/bin/sh
# Rebuilds Island/botface.js from face.ts. Run after a change to the app's
# botAvatar.ts, botShapes.ts or botFaceSvg.ts; needs `pnpm install` done at the
# root. The output is checked in so building the island needs no Node.
set -e
cd "$(dirname "$0")"
NODE_PATH=../../desktop/node_modules npx --yes esbuild@0.28 face.ts --bundle --format=iife --minify \
  --alias:@=../../desktop/src --outfile=../Island/botface.js
