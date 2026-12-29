package application

import (
	"testing"

	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"

	"github.com/coollabsio/coolify-cli/internal/models"
)

func TestListDomains(t *testing.T) {
	fqdn := "https://app.example.com"
	empty := ""
	compose := models.ComposeDomains{
		{Name: "api", Domain: "https://api.example.com"},
		{Name: "web", Domain: "https://example.com"},
	}

	assert.Equal(t, &fqdn, listDomains(models.Application{FQDN: &fqdn, DockerComposeDomains: compose}))
	assert.Nil(t, listDomains(models.Application{}))
	assert.Equal(t, &empty, listDomains(models.Application{FQDN: &empty}))

	got := listDomains(models.Application{DockerComposeDomains: compose})
	require.NotNil(t, got)
	assert.Equal(t, "api=https://api.example.com; web=https://example.com", *got)

	got = listDomains(models.Application{FQDN: &empty, DockerComposeDomains: compose})
	require.NotNil(t, got)
	assert.Equal(t, "api=https://api.example.com; web=https://example.com", *got)
}
