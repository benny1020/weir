#!/bin/sh
# Weir writes one line of JSON to stdin and reads lines of JSON from stdout.
# Any language that can do this can be an extension. See docs/extensions.md.
read -r call
echo '{"log":"called"}'
echo '{"id":1,"result":{"result":{"title":"Echo","conclusion":"Hi","body":"Hi","decisions":[],"risks":[],"checks":[],"files":[],"questions":[],"findings":[],"verdict":"none"},"session":null,"tokens":0}}'
