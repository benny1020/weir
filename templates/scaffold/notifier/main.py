from weir import extension


def send(config, event, log, **_):
    """`event["kind"]` is waiting, failed or done."""
    log(f"{event['kind']} for {config['to']}: {event['title']}")
    return {}


extension({"notify:send": send})
