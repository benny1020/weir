from weir import extension


def poll(config, secrets, cursor, emit, log, **_):
    """Called every few minutes. Emit everything you see: Weir starts one run for each id, once."""
    log(f"Looking at {config['list']}")
    emit("example-1", {"title": "Example", "text": "What should be done"})
    return {"cursor": cursor}  # comes back as `cursor` the next time


extension({"poll:item": poll})
