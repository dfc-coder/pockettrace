import sys

from pockettrace_sdk import Trace, send


def main(port, name):
    trace = Trace(name, app="python")
    parent = trace.span("demo.parent_step")
    child = trace.span("demo.failed_step", parent=parent)
    child.finish("failed", error={"message": "synthetic failure"})
    parent.finish("failed")
    trace.finish("failed")
    send(trace.snapshot(), port=int(port))
    print(trace.id)


if __name__ == "__main__":
    main(*sys.argv[1:])
