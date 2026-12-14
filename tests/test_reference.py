"""Replay every tests/fml/*.xml on a running Greta and compare with tests/golden/.

Needs Greta running `minimal-headless-activemq` (skipped otherwise):
    run minimal-headless-activemq
    uv run pytest tests/

On failure, the new capture is written to tests/output/<name>/ (same format as golden).
"""
from __future__ import annotations

import asyncio
import socket
import sys
import time
from pathlib import Path

import pytest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from greta_client import GretaClient, read_fml  # noqa: E402

from reference import capture, compare, load, load_tolerances, save  # noqa: E402

FML = sorted((HERE / "fml").glob("*.xml"))
PAUSE_S = 1.5  # same pause as record.py: Greta returns to rest between files


def greta_running(host: str = "localhost", port: int = 61613) -> bool:
    try:
        with socket.create_connection((host, port), timeout=1):
            return True
    except OSError:
        return False


pytestmark = pytest.mark.skipif(not greta_running(), reason="Greta is not running (run minimal-headless-activemq)")


async def _capture(fml: str):
    async with GretaClient() as greta:
        return await capture(greta, fml)


@pytest.mark.parametrize("path", FML, ids=[p.stem for p in FML])
def test_reference(path: Path):
    golden = HERE / "golden" / path.stem
    if not golden.is_dir():
        pytest.skip(f"no reference: uv run python tests/record.py {path.stem}")
    new = asyncio.run(_capture(read_fml(path)))
    time.sleep(PAUSE_S)
    problems = compare(load(golden), new, load_tolerances(HERE / "tolerances.toml", path.stem))
    if problems:
        save(new, HERE / "output" / path.stem, {"fml": path.name})
        pytest.fail(f"{path.name} differs from tests/golden/{path.stem} "
                    f"(capture saved in tests/output/{path.stem}):\n  " + "\n  ".join(problems))
