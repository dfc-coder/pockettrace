package main

import (
	"fmt"
	"log"
	"os"
	"strconv"

	pockettrace "github.com/dfc-coder/pockettrace/sdk/go"
)

func check(err error) {
	if err != nil {
		log.Fatal(err)
	}
}

func main() {
	if len(os.Args) != 3 {
		log.Fatal("usage: demo PORT TRACE_NAME")
	}
	port, err := strconv.ParseUint(os.Args[1], 10, 16)
	check(err)
	trace := pockettrace.NewTrace(os.Args[2], "go")
	parent, err := trace.Span("demo.parent_step", nil)
	check(err)
	child, err := trace.Span("demo.failed_step", parent)
	check(err)
	check(child.Finish(pockettrace.Failed, pockettrace.Payload{Error: map[string]string{"message": "synthetic failure"}}))
	check(parent.Finish(pockettrace.Failed, pockettrace.Payload{}))
	check(trace.Finish(pockettrace.Failed, pockettrace.Payload{}))
	body, err := trace.Snapshot()
	check(err)
	check(pockettrace.Send(body, uint16(port)))
	fmt.Println(trace.ID())
}
