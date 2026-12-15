#!/bin/bash
export PATH=$HOME/.nvm/versions/node/v24.22.3/bin:$PATH
cd /tmp/az-touch-102/harness
exec node cdp.js "$@"
