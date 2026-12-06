package pockettrace

import (
	"bytes"
	"encoding/json"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"testing"
)

func TestTrace(t *testing.T) {
	trace := NewTrace("example", "")
	parent, err := trace.Span("parent", nil)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := NewTrace("other", "").Span("bad", parent); err == nil {
		t.Fatal("foreign span accepted")
	}
	child, err := trace.Span("child", parent)
	if err != nil {
		t.Fatal(err)
	}
	if err := trace.Finish(OK, Payload{}); err == nil {
		t.Fatal("unfinished spans accepted")
	}
	if err := child.Finish(Failed, Payload{Error: map[string]string{"message": "synthetic"}}); err != nil {
		t.Fatal(err)
	}
	if err := parent.Finish(OK, Payload{}); err != nil {
		t.Fatal(err)
	}
	if err := trace.Finish(Failed, Payload{}); err != nil {
		t.Fatal(err)
	}
	if err := child.Finish(OK, Payload{}); err == nil {
		t.Fatal("span finished twice")
	}
	raw, err := trace.Snapshot()
	if err != nil {
		t.Fatal(err)
	}
	again, err := trace.Snapshot()
	if err != nil || !bytes.Equal(raw, again) {
		t.Fatal("snapshot changed")
	}
	var snapshot struct {
		Spans []struct {
			ID     string
			Parent string `json:"parent_span_id"`
			Status string
			Error  map[string]string
		}
	}
	if err := json.Unmarshal(raw, &snapshot); err != nil {
		t.Fatal(err)
	}
	spans := snapshot.Spans
	if len(spans) != 2 || spans[1].Parent != spans[0].ID || spans[1].Status != "failed" || spans[1].Error["message"] != "synthetic" {
		t.Fatal("nested span mismatch")
	}
}

func TestSendIncludesBoundedResponseReasons(t *testing.T) {
	cases := []struct {
		status int
		body   string
		want   string
	}{
		{http.StatusBadRequest, "bad request: trace name is too long: max 200\n", "trace name is too long"},
		{http.StatusConflict, "conflict: conflicting trace id: abc\n", "abc"},
		{http.StatusBadRequest, strings.Repeat("x", 300), strings.Repeat("x", 200)},
		{http.StatusInternalServerError, "", "PocketTrace returned HTTP 500"},
	}
	for _, tc := range cases {
		server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.WriteHeader(tc.status)
			_, _ = io.WriteString(w, tc.body)
		}))
		_, rawPort, _ := net.SplitHostPort(server.Listener.Addr().String())
		port, _ := strconv.ParseUint(rawPort, 10, 16)
		err := Send([]byte("{}"), uint16(port))
		server.Close()
		statusText := "PocketTrace returned HTTP " + strconv.Itoa(tc.status)
		if err == nil || !strings.Contains(err.Error(), statusText) || !strings.Contains(err.Error(), tc.want) {
			t.Errorf("status %d: expected error containing %q and %q, got %v", tc.status, statusText, tc.want, err)
		}
		if tc.status == http.StatusBadRequest && len(tc.body) == 300 {
			constPrefix := "PocketTrace returned HTTP 400: "
			if err == nil || len(strings.TrimPrefix(err.Error(), constPrefix)) != 200 {
				t.Errorf("long reason was not truncated to 200 characters: %v", err)
			}
		}
		if tc.status == http.StatusInternalServerError && (err == nil || err.Error() != tc.want) {
			t.Errorf("empty body error = %v, want %q", err, tc.want)
		}
	}
}

func TestSend(t *testing.T) {
	calls := make(chan string, 4)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, req *http.Request) {
		body, _ := io.ReadAll(req.Body)
		calls <- req.URL.Path + string(body)
		if len(calls) > 1 {
			http.Redirect(w, req, "/must-not-follow", http.StatusTemporaryRedirect)
		}
	}))
	_, rawPort, _ := net.SplitHostPort(server.Listener.Addr().String())
	port, _ := strconv.ParseUint(rawPort, 10, 16)
	if err := Send([]byte("{}"), uint16(port)); err != nil {
		t.Fatal(err)
	}
	if err := Send([]byte("{}"), uint16(port)); err == nil || !strings.Contains(err.Error(), "307") {
		t.Fatalf("expected 307: %v", err)
	}
	if err := Send(make([]byte, 1024*1024+1), uint16(port)); err == nil {
		t.Fatal("oversize accepted")
	}
	if len(calls) != 2 || <-calls != "/api/snapshots{}" || <-calls != "/api/snapshots{}" {
		t.Fatal("unexpected requests")
	}
	server.Close()
	if err := Send([]byte("{}"), uint16(port)); err == nil || err.Error() != "PocketTrace request failed" {
		t.Fatalf("expected generic transport error, got %v", err)
	}
}
