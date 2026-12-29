from weir import Trigger, start


class Item(Trigger):
    def poll(self, call):
        """Called every few minutes. Emit everything you see: Weir starts one run for each id, once."""
        call.log(f"Looking at {call.config['list']}")
        call.emit("example-1", {"title": "Example", "text": "What should be done"})
        return {"cursor": call.cursor}  # comes back as `call.cursor` the next time


start(triggers={"item": Item()})
