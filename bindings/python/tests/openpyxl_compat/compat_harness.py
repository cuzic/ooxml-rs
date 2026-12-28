"""Imported by cases: record(label, value) appends a JSON-normalised line to $RECORD."""
import datetime as dt
import json
import os
from decimal import Decimal


def norm(v):
    if isinstance(v, bool) or v is None or isinstance(v, (int, float, str)):
        return v
    if isinstance(v, Decimal):
        return float(v)  # normalised: upstream keeps Decimal in memory, native reads back a float
    if isinstance(v, (dt.datetime, dt.date, dt.time)):
        return {"$" + type(v).__name__: v.isoformat()}
    if isinstance(v, dt.timedelta):
        return {"$timedelta": v.total_seconds()}
    if isinstance(v, (list, tuple)):
        return [norm(x) for x in v]
    if isinstance(v, dict):
        return {str(k): norm(x) for k, x in v.items()}
    return {"$repr": repr(v)}


def record(label, value):
    with open(os.environ["RECORD"], "a", encoding="utf-8") as f:
        f.write(json.dumps([label, norm(value)]) + "\n")
