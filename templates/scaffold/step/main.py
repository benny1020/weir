from weir import extension


def greet(config, dry_run, context, log, **_):
    """Called when it is this step's turn. `dry_run` is true in a test run: change nothing outside then."""
    log(f"Run {context.get('run_id')}")
    return {"output": {"text": f"Hello, {config['name']}"}}


extension({"run:greet": greet})
