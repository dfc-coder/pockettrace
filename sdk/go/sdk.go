// Package pockettrace builds snapshots and sends them explicitly to a local collector.
// A Trace and its spans should be mutated by one goroutine at a time.
package pockettrace

import (
	"bytes"
	"crypto/rand"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"
	"unicode"
)

const DefaultPort uint16 = 4319
const maxBytes = 1024 * 1024

type Status string

const (
	OK     Status = "ok"
	Failed Status = "failed"
)

type Payload struct {
	Input      any `json:"input,omitempty"`
	Output     any `json:"output,omitempty"`
	Attributes any `json:"attributes,omitempty"`
	Error      any `json:"error,omitempty"`
}

type entry struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	App      string `json:"app,omitempty"`
	TraceID  string `json:"trace_id,omitempty"`
	ParentID string `json:"parent_span_id,omitempty"`
	Duration int64  `json:"duration_ms"`
	Status   Status `json:"status"`
	Payload
}

type run struct {
	entry    entry
	started  time.Time
	finished json.RawMessage
}

func newRun(name string) run {
	return run{entry: entry{ID: rand.Text(), Name: name}, started: time.Now()}
}

func (r *run) finish(status Status, payload Payload) error {
	if r.finished != nil {
		return errors.New("run is already finished")
	}
	if status != OK && status != Failed {
		return errors.New("status must be ok or failed")
	}
	completed := r.entry
	completed.Duration = time.Since(r.started).Milliseconds()
	completed.Status = status
	completed.Payload = payload
	encoded, err := json.Marshal(completed)
	if err != nil {
		return errors.New("value is not serializable as JSON")
	}
	r.finished = encoded
	return nil
}

type Trace struct {
	run   run
	spans []*Span
}

type Span struct {
	run   run
	owner *Trace
}

func NewTrace(name, app string) *Trace {
	run := newRun(name)
	run.entry.App = app
	return &Trace{run: run}
}

func (t *Trace) ID() string { return t.run.entry.ID }

func (t *Trace) Span(name string, parent *Span) (*Span, error) {
	if t.run.finished != nil {
		return nil, errors.New("trace is already finished")
	}
	if parent != nil && (parent.owner != t || parent.run.finished != nil) {
		return nil, errors.New("parent must be an open span of this trace")
	}
	span := &Span{run: newRun(name), owner: t}
	span.run.entry.TraceID = t.ID()
	if parent != nil {
		span.run.entry.ParentID = parent.run.entry.ID
	}
	t.spans = append(t.spans, span)
	return span, nil
}

func (s *Span) Finish(status Status, payload Payload) error { return s.run.finish(status, payload) }

func (t *Trace) Finish(status Status, payload Payload) error {
	for _, span := range t.spans {
		if span.run.finished == nil {
			return errors.New("trace has unfinished spans")
		}
	}
	return t.run.finish(status, payload)
}

// Snapshot returns a copy. Keep its bytes unchanged if retrying a failed send.
func (t *Trace) Snapshot() ([]byte, error) {
	if t.run.finished == nil {
		return nil, errors.New("finish the trace before creating a snapshot")
	}
	spans := make([]json.RawMessage, 0, len(t.spans))
	size := len(t.run.finished)
	for _, span := range t.spans {
		size += len(span.run.finished) + 1
		if size > maxBytes {
			return nil, errors.New("snapshot exceeds the 1 MiB limit")
		}
		spans = append(spans, span.run.finished)
	}
	doc := struct {
		Version int               `json:"schema_version"`
		Traces  []json.RawMessage `json:"traces"`
		Spans   []json.RawMessage `json:"spans"`
	}{1, []json.RawMessage{t.run.finished}, spans}
	body, err := json.Marshal(doc)
	if err != nil {
		return nil, errors.New("value is not serializable as JSON")
	}
	if len(body) > maxBytes {
		return nil, errors.New("snapshot exceeds the 1 MiB limit")
	}
	return body, nil
}

func Send(snapshot []byte, port uint16) error {
	if port == 0 {
		return errors.New("invalid PocketTrace port")
	}
	if len(snapshot) > maxBytes {
		return errors.New("snapshot exceeds the 1 MiB limit")
	}
	client := http.Client{
		Timeout:       2 * time.Second,
		Transport:     &http.Transport{DisableKeepAlives: true},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
	req, err := http.NewRequest("POST", fmt.Sprintf("http://127.0.0.1:%d/api/snapshots", port), bytes.NewReader(snapshot))
	if err != nil {
		return errors.New("PocketTrace request failed")
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := client.Do(req)
	if err != nil {
		return errors.New("PocketTrace request failed")
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		body, _ := io.ReadAll(io.LimitReader(resp.Body, 512))
		reason := strings.ToValidUTF8(string(body), "�")
		reason = strings.Map(func(r rune) rune {
			if unicode.IsControl(r) {
				return ' '
			}
			return r
		}, reason)
		reason = strings.TrimSpace(reason)
		runes := []rune(reason)
		if len(runes) > 200 {
			reason = string(runes[:200])
		}
		message := fmt.Sprintf("PocketTrace returned HTTP %d", resp.StatusCode)
		if reason != "" {
			message += ": " + reason
		}
		return fmt.Errorf("%s", message)
	}
	return nil
}
