"""Replay every tests/fml/*.xml on a running Greta and compare with tests/golden/.

Needs Greta running `minimal-headless-activemq` (skipped otherwise; with GRETA_REQUIRED set,
as in CI, a missing Greta is an error instead):
    run minimal-headless-activemq
    uv run pytest tests/

A capture passes if it matches tests/golden/<name>/ or one of its variants (subfolders), for
FML where the Behavior Planner randomly picks between several behaviours.
On failure, the new capture is written to tests/output/<name>/ (same format as golden).
"""
from __future__ import annotations

import asyncio
import os
import socket
import sys
import time
from pathlib import Path

import pytest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from greta_client import GretaClient, read_fml  # noqa: E402

from reference import capture, compare, load, load_tolerances, references, save  # noqa: E402

FML = sorted((HERE / "fml").glob("*.xml"))
PAUSE_S = 1.5  # same pause as record.py: Greta returns to rest between files


def greta_running(host: str = "localhost", port: int = 61613) -> bool:
    try:
        with socket.create_connection((host, port), timeout=1):
            return True
    except OSError:
        return False


if os.environ.get("GRETA_REQUIRED") and not greta_running():
    raise RuntimeError("GRETA_REQUIRED is set but Greta is not running on port 61613")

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
    tol = load_tolerances(HERE / "tolerances.toml", path.stem)
    results = [(ref, compare(load(ref), new, tol)) for ref in references(golden)]
    if all(problems for _, problems in results):
        save(new, HERE / "output" / path.stem, {"fml": path.name})
        report = "\n".join(f"against {ref.relative_to(HERE).as_posix()}:\n  " + "\n  ".join(problems)
                           for ref, problems in results)
        pytest.fail(f"{path.name} matches no reference (capture saved in tests/output/{path.stem}):\n"
                    + report)
