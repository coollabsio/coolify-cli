package models

import (
	"encoding/json"
	"testing"

	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

func TestApplication_UnmarshalDockerComposeDomains(t *testing.T) {
	// The API sends docker_compose_domains as a JSON-encoded string.
	var app Application
	err := json.Unmarshal([]byte(`{
		"uuid":"app-uuid",
		"docker_compose_domains":"{\"web\":{\"domain\":\"https:\\/\\/emr.example.org\"},\"rustfs-server\":{\"domain\":\"https:\\/\\/storage.example.org\"},\"worker\":{\"domain\":null}}"
	}`), &app)

	require.NoError(t, err)
	assert.Equal(t, ComposeDomains{
		{Name: "rustfs-server", Domain: "https://storage.example.org"},
		{Name: "web", Domain: "https://emr.example.org"},
	}, app.DockerComposeDomains)
}

func TestComposeDomains_UnmarshalJSON(t *testing.T) {
	tests := []struct {
		name string
		in   string
		want ComposeDomains
	}{
		{"null", `null`, nil},
		{"empty string", `""`, nil},
		{"empty object in a string", `"{}"`, nil},
		{"empty list", `[]`, nil},
		{"object", `{"api":{"domain":"https://api.example.com,https://api2.example.com"},"db":{"domain":""}}`,
			ComposeDomains{{Name: "api", Domain: "https://api.example.com,https://api2.example.com"}}},
		{"list", `[{"name":"web","domain":"https://b.example.com"},{"name":"api","domain":"https://a.example.com"}]`,
			ComposeDomains{{Name: "api", Domain: "https://a.example.com"}, {Name: "web", Domain: "https://b.example.com"}}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			var got ComposeDomains
			require.NoError(t, json.Unmarshal([]byte(tt.in), &got))
			assert.Equal(t, tt.want, got)
		})
	}
}

func TestComposeDomains_UnmarshalJSON_Invalid(t *testing.T) {
	var got ComposeDomains
	assert.Error(t, json.Unmarshal([]byte(`"not json"`), &got))
	assert.Error(t, json.Unmarshal([]byte(`42`), &got))
}

func TestComposeDomains_MarshalAndString(t *testing.T) {
	domains := ComposeDomains{
		{Name: "api", Domain: "https://api.example.com"},
		{Name: "web", Domain: "https://example.com,https://www.example.com"},
	}

	out, err := json.Marshal(Application{UUID: "app-uuid", DockerComposeDomains: domains})
	require.NoError(t, err)
	assert.Contains(t, string(out), `"docker_compose_domains":[{"name":"api","domain":"https://api.example.com"},{"name":"web","domain":"https://example.com,https://www.example.com"}]`)
	assert.Equal(t, "api=https://api.example.com; web=https://example.com,https://www.example.com", domains.String())

	out, err = json.Marshal(Application{UUID: "app-uuid"})
	require.NoError(t, err)
	assert.NotContains(t, string(out), "docker_compose_domains")
}
