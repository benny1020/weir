from weir import Notifier, start


class Send(Notifier):
    def notify(self, call):
        """`call.event["kind"]` is waiting, failed or done."""
        call.log(f"{call.event['kind']} for {call.config['to']}: {call.event['title']}")


start(notifiers={"send": Send()})
