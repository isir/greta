#!/bin/sh
# Pass-through TTS worker, for GRETA_TTS_WORKER: runs the Python worker and copies what AzureTTS.java sends it to
# $GRETA_TTS_TEE/requests.bin and what it answers to $GRETA_TTS_TEE/responses.txt. Used by record.py only.
# Started like the real worker, in bin/Common/Data/AzureTTS.
tee "$GRETA_TTS_TEE/requests.bin" | uv run --project . python -u azuretts_server.py | tee "$GRETA_TTS_TEE/responses.txt"
