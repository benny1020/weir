from weir import Step, start


class Greet(Step):
    def run(self, call):
        """Called when it is this step's turn. `call.dry_run` is true in a test run: change nothing outside then."""
        call.log(f"Run {call.context.get('run_id')}")
        return {"output": {"text": f"Hello, {call.config['name']}"}}


start(steps={"greet": Greet()})
