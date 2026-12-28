#!/bin/sh
# Weir writes one line of JSON to stdin and reads lines of JSON from stdout.
# Any language that can do this can be an extension. See docs/extensions.md.
read -r call
echo '{"log":"called"}'
echo '{"emit":{"id":"example-1","data":{"title":"Example","text":"What should be done"}}}'
echo '{"id":1,"result":{}}'
