package cli

import (
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync/atomic"
	"testing"

	"github.com/spf13/cobra"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"

	"github.com/coollabsio/coolify-cli/internal/config"
)

// fakeInstance is a Coolify instance that exchanges "ci-jwt" for
// "1|short-lived" and records the Authorization header of /api/v1/version.
type fakeInstance struct {
	*httptest.Server
	exchanges  atomic.Int32
	authHeader atomic.Value
}

func newFakeInstance(t *testing.T) *fakeInstance {
	t.Helper()
	f := &fakeInstance{}
	f.Server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/v1/auth/oidc/token":
			f.exchanges.Add(1)
			_, _ = w.Write([]byte(`{"access_token":"1|short-lived","token_type":"Bearer","expires_in":900}`))
		case "/api/v1/version":
			f.authHeader.Store(r.Header.Get("Authorization"))
			_, _ = w.Write([]byte(`"4.1.0"`))
		default:
			http.NotFound(w, r)
		}
	}))
	t.Cleanup(f.Close)
	return f
}

// isolate gives the test an empty environment for the CLI and a config file
// with the given instances.
func isolate(t *testing.T, instances ...config.Instance) {
	t.Helper()
	home := t.TempDir()
	t.Setenv("HOME", home)
	for _, key := range []string{"COOLIFY_URL", "COOLIFY_ID_TOKEN", "COOLIFY_OIDC_AUDIENCE", "GITHUB_ACTIONS", "ACTIONS_ID_TOKEN_REQUEST_URL", "ACTIONS_ID_TOKEN_REQUEST_TOKEN"} {
		t.Setenv(key, "")
		require.NoError(t, os.Unsetenv(key))
	}
	trustedPublishingTokens.Clear()
	t.Cleanup(trustedPublishingTokens.Clear)

	cfg := config.New()
	cfg.Instances = instances
	require.NoError(t, config.SaveToFile(filepath.Join(home, ".config", "coolify", "config.json"), cfg))
}

func newCmd(args ...string) *cobra.Command {
	cmd := &cobra.Command{Use: "test"}
	cmd.Flags().String("token", "", "")
	cmd.Flags().String("context", "", "")
	cmd.Flags().Bool("debug", false, "")
	_ = cmd.Flags().Parse(args)
	cmd.SetContext(context.Background())
	return cmd
}

// sentToken makes one API call with the client of cmd and returns the
// Authorization header that the instance received.
func sentToken(t *testing.T, f *fakeInstance, cmd *cobra.Command) string {
	t.Helper()
	client, err := GetAPIClient(cmd)
	require.NoError(t, err)
	_, err = client.GetVersion(context.Background())
	require.NoError(t, err)
	return f.authHeader.Load().(string)
}

func TestGetAPIClient_COOLIFY_URLWithoutConfig_UsesTrustedPublishing(t *testing.T) {
	f := newFakeInstance(t)
	isolate(t)
	t.Setenv("COOLIFY_URL", f.URL+"/")
	t.Setenv("COOLIFY_ID_TOKEN", "ci-jwt")

	assert.Equal(t, "Bearer 1|short-lived", sentToken(t, f, newCmd()))
	// A second client in the same run reuses the token: an ID token is single-use.
	assert.Equal(t, "Bearer 1|short-lived", sentToken(t, f, newCmd()))
	assert.Equal(t, int32(1), f.exchanges.Load())
}

func TestGetAPIClient_DefaultContextWithoutToken_UsesTrustedPublishing(t *testing.T) {
	f := newFakeInstance(t)
	isolate(t, config.Instance{Name: "prod", FQDN: f.URL, Default: true})
	t.Setenv("COOLIFY_ID_TOKEN", "ci-jwt")

	assert.Equal(t, "Bearer 1|short-lived", sentToken(t, f, newCmd()))
}

func TestGetAPIClient_ExplicitTokenWinsOverTrustedPublishing(t *testing.T) {
	t.Run("--token flag", func(t *testing.T) {
		f := newFakeInstance(t)
		isolate(t)
		t.Setenv("COOLIFY_URL", f.URL)
		t.Setenv("COOLIFY_ID_TOKEN", "ci-jwt")

		assert.Equal(t, "Bearer flag-token", sentToken(t, f, newCmd("--token", "flag-token")))
		assert.Equal(t, int32(0), f.exchanges.Load())
	})

	t.Run("context token", func(t *testing.T) {
		f := newFakeInstance(t)
		isolate(t, config.Instance{Name: "prod", FQDN: f.URL, Token: "context-token", Default: true})
		t.Setenv("COOLIFY_ID_TOKEN", "ci-jwt")

		assert.Equal(t, "Bearer context-token", sentToken(t, f, newCmd()))
		assert.Equal(t, int32(0), f.exchanges.Load())
	})
}

func TestGetAPIClient_ContextFlagWinsOverCOOLIFY_URL(t *testing.T) {
	f := newFakeInstance(t)
	isolate(t, config.Instance{Name: "prod", FQDN: f.URL, Token: "context-token"})
	t.Setenv("COOLIFY_URL", "https://unused.example.com")

	assert.Equal(t, "Bearer context-token", sentToken(t, f, newCmd("--context", "prod")))
}

func TestGetAPIClient_NoOIDCSource_KeepsEmptyToken(t *testing.T) {
	f := newFakeInstance(t)
	isolate(t, config.Instance{Name: "prod", FQDN: f.URL, Default: true})

	assert.Equal(t, "Bearer", sentToken(t, f, newCmd()))
	assert.Equal(t, int32(0), f.exchanges.Load())
}

func TestGetAPIClient_InvalidCOOLIFY_URL(t *testing.T) {
	isolate(t)
	t.Setenv("COOLIFY_URL", "coolify.example.com")

	_, err := GetAPIClient(newCmd())

	require.ErrorContains(t, err, "COOLIFY_URL must start with http:// or https://")
}
