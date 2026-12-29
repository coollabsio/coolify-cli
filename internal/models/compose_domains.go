package models

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
	"strings"
)

// ComposeDomains holds the domains of the services of a Docker Compose application,
// in the same shape that app create and app update send.
//
// The API returns docker_compose_domains as a JSON-encoded string, for example
// "{\"web\":{\"domain\":\"https://example.com\"}}". It decodes from that string,
// from the same object unencoded, or from a list of {name, domain} items.
// Services without a domain are left out, and the list is sorted by service name.
type ComposeDomains []DockerComposeDomain

// UnmarshalJSON accepts a JSON-encoded string, an object keyed by service name, or a list.
func (d *ComposeDomains) UnmarshalJSON(data []byte) error {
	trimmed := bytes.TrimSpace(data)
	if len(trimmed) == 0 || bytes.Equal(trimmed, []byte("null")) {
		*d = nil
		return nil
	}

	switch trimmed[0] {
	case '"':
		var encoded string
		if err := json.Unmarshal(trimmed, &encoded); err != nil {
			return err
		}
		if strings.TrimSpace(encoded) == "" {
			*d = nil
			return nil
		}
		if err := d.UnmarshalJSON([]byte(encoded)); err != nil {
			return fmt.Errorf("invalid docker_compose_domains %q: %w", encoded, err)
		}
		return nil
	case '{':
		var raw map[string]struct {
			Domain *string `json:"domain"`
		}
		if err := json.Unmarshal(trimmed, &raw); err != nil {
			return err
		}
		domains := make(ComposeDomains, 0, len(raw))
		for name, entry := range raw {
			if entry.Domain == nil || strings.TrimSpace(*entry.Domain) == "" {
				continue
			}
			domains = append(domains, DockerComposeDomain{Name: name, Domain: *entry.Domain})
		}
		*d = domains.sorted()
		return nil
	case '[':
		var list []DockerComposeDomain
		if err := json.Unmarshal(trimmed, &list); err != nil {
			return err
		}
		domains := make(ComposeDomains, 0, len(list))
		for _, entry := range list {
			if strings.TrimSpace(entry.Domain) == "" {
				continue
			}
			domains = append(domains, entry)
		}
		*d = domains.sorted()
		return nil
	default:
		return fmt.Errorf("unexpected docker_compose_domains value: %s", trimmed)
	}
}

func (d ComposeDomains) sorted() ComposeDomains {
	if len(d) == 0 {
		return nil
	}
	sort.SliceStable(d, func(i, j int) bool { return d[i].Name < d[j].Name })
	return d
}

// String lists the domains as service=url pairs, in the format --compose-domain takes.
func (d ComposeDomains) String() string {
	parts := make([]string, 0, len(d))
	for _, entry := range d {
		parts = append(parts, entry.Name+"="+entry.Domain)
	}
	return strings.Join(parts, "; ")
}
