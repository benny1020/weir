#!/bin/sh
# Weir writes one line of JSON to stdin and reads lines of JSON from stdout.
# Any language that can do this can be an extension. See docs/extensions.md.
read -r call
echo '{"log":"called"}'
name=$(printf '%s' "$call" | sed -n 's/.*"name":"\([^"]*\)".*/\1/p')
echo "{\"id\":1,\"result\":{\"output\":{\"text\":\"Hello, $name\"}}}"
